//! Durable activity for the single administrator. Build outcomes are committed
//! by the build_result trigger. Other alerts describe conditions that can clear.
use crate::{
    AppState,
    api::AdminSession,
    builds::Event,
    error::{ApiError, ApiResult},
    selection,
    versions::Availability,
};
use axum::{
    Json,
    extract::{Query, State},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::FromRow;
use std::collections::HashSet;

#[derive(FromRow, Serialize, Deserialize)]
pub struct Preferences {
    retention: i64,
    successes: bool,
    automatic: bool,
    updates: bool,
}
async fn prefs(s: &AppState) -> ApiResult<Preferences> {
    Ok(sqlx::query_as("SELECT * FROM notification_preferences")
        .fetch_one(&s.db)
        .await?)
}
pub async fn save(
    _: AdminSession,
    State(s): State<AppState>,
    Json(p): Json<Preferences>,
) -> ApiResult<Json<Preferences>> {
    if !(1..=365).contains(&p.retention) {
        return Err(ApiError::BadRequest("Choose 1 to 365 days".into()));
    }
    sqlx::query("UPDATE notification_preferences SET retention=?,successes=?,automatic=?,updates=?")
        .bind(p.retention)
        .bind(p.successes)
        .bind(p.automatic)
        .bind(p.updates)
        .execute(&s.db)
        .await?;
    s.activity.notify_one();
    Ok(Json(p))
}
#[derive(Serialize, FromRow)]
struct Entry {
    id: i64,
    kind: String,
    title: String,
    detail: String,
    href: String,
    attention: bool,
    updated_at: i64,
    read_at: Option<i64>,
    dismissed_at: Option<i64>,
    resolved_at: Option<i64>,
}
#[derive(Deserialize, Default)]
pub struct Filter {
    pub view: Option<String>,
    pub q: Option<String>,
    pub offset: Option<i64>,
    /// Items per page, at most 30. 0 returns only the counts and preferences.
    pub limit: Option<i64>,
}
pub async fn feed(s: &AppState, f: Filter) -> ApiResult<Value> {
    let unread: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE read_at IS NULL AND dismissed_at IS NULL AND resolved_at IS NULL",
    )
    .fetch_one(&s.db)
    .await?;
    let limit = f.limit.unwrap_or(30).clamp(0, 30);
    if limit == 0 {
        return Ok(json!({"items":[],"more":false,"unread":unread,"preferences":prefs(s).await?}));
    }
    let mut rows:Vec<Entry>=sqlx::query_as("SELECT * FROM notifications WHERE
 CASE ? WHEN 'dismissed' THEN dismissed_at IS NOT NULL WHEN 'attention' THEN attention AND resolved_at IS NULL AND dismissed_at IS NULL
 WHEN 'unread' THEN read_at IS NULL AND resolved_at IS NULL AND dismissed_at IS NULL ELSE dismissed_at IS NULL END
 AND instr(lower(title||' '||detail),lower(?))>0 ORDER BY updated_at DESC,id DESC LIMIT ? OFFSET ?")
 .bind(f.view.unwrap_or_default()).bind(f.q.unwrap_or_default()).bind(limit + 1).bind(f.offset.unwrap_or_default().max(0)).fetch_all(&s.db).await?;
    let more = rows.len() as i64 > limit;
    rows.truncate(limit as usize);
    Ok(json!({"items":rows,"more":more,"unread":unread,"preferences":prefs(s).await?}))
}
pub async fn list(_: AdminSession, State(s): State<AppState>, Query(f): Query<Filter>) -> ApiResult<Json<Value>> {
    Ok(Json(feed(&s, f).await?))
}
#[derive(Deserialize)]
pub struct Change {
    action: String,
    id: Option<i64>,
}
pub async fn mark(s: &AppState, action: &str, id: Option<i64>) -> ApiResult<Value> {
    let stmt = match action {
        "read_all" => {
            "UPDATE notifications SET read_at=unixepoch() WHERE read_at IS NULL AND dismissed_at IS NULL AND ? IS NULL"
        }
        "read" => "UPDATE notifications SET read_at=unixepoch() WHERE id=?",
        "unread" => "UPDATE notifications SET read_at=NULL WHERE id=? AND resolved_at IS NULL",
        "dismiss" => "UPDATE notifications SET dismissed_at=unixepoch(),read_at=unixepoch() WHERE id=?",
        "restore" => "UPDATE notifications SET dismissed_at=NULL WHERE id=?",
        _ => return Err(ApiError::BadRequest("Unknown notification action".into())),
    };
    let count = sqlx::query(stmt).bind(id).execute(&s.db).await?.rows_affected();
    if count == 0 && action != "read_all" {
        return Err(ApiError::NotFound);
    }
    s.builds.send(Event::Notifications);
    Ok(json!({"changed":count}))
}
pub async fn change(_: AdminSession, State(s): State<AppState>, Json(c): Json<Change>) -> ApiResult<Json<Value>> {
    Ok(Json(mark(&s, &c.action, c.id).await?))
}

pub async fn put(
    s: &AppState,
    key: &str,
    kind: &str,
    title: &str,
    detail: &str,
    href: &str,
    attention: bool,
) -> ApiResult<()> {
    let changed=sqlx::query("INSERT INTO notifications(fingerprint,kind,title,detail,href,attention) VALUES(?,?,?,?,?,?)
 ON CONFLICT(fingerprint) WHERE resolved_at IS NULL DO UPDATE SET title=excluded.title,detail=excluded.detail,href=excluded.href,
 updated_at=unixepoch(),read_at=NULL,dismissed_at=NULL
 WHERE title<>excluded.title OR detail<>excluded.detail OR href<>excluded.href")
 .bind(key).bind(kind).bind(title).bind(detail).bind(href).bind(attention).execute(&s.db).await?;
    if changed.rows_affected() > 0 {
        s.builds.send(Event::Notifications)
    }
    Ok(())
}
pub async fn clear(s: &AppState, key: &str) -> ApiResult<()> {
    let r=sqlx::query("UPDATE notifications SET resolved_at=unixepoch(),read_at=coalesce(read_at,unixepoch()) WHERE fingerprint=? AND resolved_at IS NULL").bind(key).execute(&s.db).await?;
    if r.rows_affected() > 0 {
        s.builds.send(Event::Notifications)
    }
    Ok(())
}

pub async fn desktop(s: &AppState, d: &crate::morphe::DesktopStatus) -> ApiResult<()> {
    if d.latest_error.is_some() {
        return Ok(());
    }
    if let Some(v) = &d.latest
        && d.fixed_jar.is_none()
        && d.installed
            .iter()
            .any(|t| t.active && crate::metadata::compare_versions(v, &t.version).is_gt())
        && prefs(s).await?.updates
    {
        put(
            s,
            "desktop",
            "update",
            "Morphe Desktop update available",
            v,
            "/settings",
            false,
        )
        .await
    } else {
        clear(s, "desktop").await
    }
}

pub async fn checked(s: &AppState, r: &crate::automation::CheckReport) -> ApiResult<()> {
    if r.errors.is_empty() {
        clear(s, "check").await?
    } else {
        put(
            s,
            "check",
            "check",
            "Update check needs attention",
            &format!("{} errors during the last check", r.errors.len()),
            "/settings",
            true,
        )
        .await?;
    }
    let p = prefs(s).await?;
    if !r.builds_queued.is_empty() && p.automatic {
        put(
            s,
            &format!("auto:{}", r.builds_queued[0]),
            "automatic",
            "Automatic builds queued",
            &match r.builds_queued.len() {
                1 => "1 profile".to_owned(),
                n => format!("{n} profiles"),
            },
            "/builds",
            false,
        )
        .await?;
    }
    if p.updates && !r.sources_updated.is_empty() {
        put(
            s,
            &format!("applied:{}", r.finished_at),
            "update",
            "Patch sources updated",
            &r.sources_updated.join(", "),
            "/sources",
            false,
        )
        .await?;
    }
    Ok(())
}

/// Raises the notices for current conditions, recording each key in `active`.
async fn raise(s: &AppState, p: &Preferences, active: &mut HashSet<String>) -> ApiResult<()> {
    macro_rules! notice {
        ($key:expr,$kind:expr,$title:expr,$detail:expr,$href:expr,$attention:expr) => {{
            let key = $key;
            put(s, &key, $kind, $title, $detail, $href, $attention).await?;
            active.insert(key);
        }};
    }
    for key in sqlx::query_scalar::<_, String>("SELECT purpose FROM keystore WHERE backed_up_at IS NULL")
        .fetch_all(&s.db)
        .await?
    {
        notice!(
            format!("key:{key}"),
            "key",
            "Signing key needs a backup",
            &format!("Back up the {key} key before moving servers"),
            "/settings#keys",
            true
        );
    }
    for src in crate::sources::list(&s.db).await?.into_iter().filter(|v| v.enabled) {
        if src.update_available && p.updates {
            notice!(
                format!("release:{}", src.id),
                "update",
                &format!("{} update available", src.name),
                &format!(
                    "{} → {}",
                    src.pinned_tag.as_deref().unwrap_or("Current"),
                    src.latest_tag.as_deref().unwrap_or("latest")
                ),
                "/sources",
                false
            );
        }
        if src.last_error.is_some() {
            notice!(
                format!("refresh:{}", src.id),
                "refresh",
                &format!("{} refresh failed", src.name),
                "Review the source and retry",
                "/sources",
                true
            );
        }
    }
    for a in crate::apps::list_profiles(&s.db).await? {
        let app = &a.app;
        let href = format!("/apps/{}", app.id);
        if let Some(err) = &app.check_error {
            let play = err.to_lowercase().contains("play");
            notice!(
                format!("store:{}", app.id),
                "store",
                &format!("{} store check failed", app.name),
                if play {
                    "Check the Google Play connection"
                } else {
                    "Check app sources"
                },
                if play { "/settings" } else { &href },
                true
            );
        }
        let available = match Availability::load(&s.db, app).await {
            Ok(available) => available,
            Err(e) => {
                // Keep this app's notices as they are; the others still refresh.
                tracing::warn!(error=?e,app=app.id,"could not refresh app notifications");
                for profile in &a.profiles {
                    for prefix in ["apk", "version", "patches"] {
                        active.insert(format!("{prefix}:{}", profile.id));
                    }
                }
                continue;
            }
        };
        for profile in a.profiles {
            let id = profile.id;
            let sel = match selection::get(s, id).await {
                Ok(sel) => sel,
                Err(ApiError::NotFound) => continue,
                Err(e) => {
                    tracing::warn!(error=?e,profile=id,"could not refresh profile notifications");
                    for prefix in ["apk", "version", "patches"] {
                        active.insert(format!("{prefix}:{id}"));
                    }
                    continue;
                }
            };
            let link = format!("{href}?profile={id}");
            let name = format!("{} · {}", app.name, profile.name);
            let latest:Option<(Option<String>,Option<String>)>=sqlx::query_as("SELECT app_version,missing_apk FROM build WHERE profile_id=? AND status IN ('succeeded','failed') ORDER BY id DESC LIMIT 1").bind(id).fetch_optional(&s.db).await?;
            let target = sel.target_version.as_deref().or_else(|| available.newest());
            // The resolver can fall back to an older uploaded version while
            // the recommended APK is still missing.
            let recommended = sel.recommended_version.as_deref().filter(|v| {
                matches!(profile.version_mode, crate::profiles::VersionMode::Recommended)
                    && !available.has(v)
                    && target.is_none_or(|t| crate::metadata::compare_versions(v, t).is_gt())
            });
            let needed = recommended.or(target);
            let failed_missing = latest.as_ref().and_then(|b| b.1.as_deref());
            if let Some(v) = needed
                && !available.has(v)
            {
                notice!(
                    format!("apk:{id}"),
                    "apk",
                    &format!("{} needs an APK", app.name),
                    &format!("{} · Version {v}", profile.name),
                    &link,
                    true
                );
            } else if target.is_none()
                && (failed_missing.is_some() || sel.sources.iter().any(|src| src.bundle_version.is_some()))
            {
                notice!(
                    format!("apk:{id}"),
                    "apk",
                    &format!("{} needs an APK", app.name),
                    &format!("{} · Upload a compatible version", profile.name),
                    &link,
                    true
                );
            } else if let Some(v) = target
                && p.updates
                && let Some((Some(old), _)) = latest
                && crate::metadata::compare_versions(v, &old).is_gt()
            {
                notice!(
                    format!("version:{id}"),
                    "update",
                    &format!("{name} has a compatible update"),
                    &format!("{old} → {v}"),
                    &link,
                    false
                );
            }
            let count = sel
                .sources
                .iter()
                .flat_map(|src| &src.resolved.patches)
                .filter(|patch| patch.is_new)
                .count();
            if count > 0 && p.updates {
                notice!(
                    format!("patches:{id}"),
                    "patches",
                    &format!("{name} has new patches"),
                    &format!("{count} new since the last selection"),
                    &format!("{href}/profiles/{id}"),
                    false
                );
            }
        }
    }
    Ok(())
}

pub async fn reconcile(s: &AppState) -> ApiResult<()> {
    let p = prefs(s).await?;
    if !p.updates {
        clear(s, "desktop").await?;
    }
    let mut active = HashSet::new();
    // Clearing what wasn't raised is only safe after a complete pass; the
    // resolution and pruning below run either way.
    let complete = match raise(s, &p, &mut active).await {
        Ok(()) => true,
        Err(e) => {
            tracing::warn!(error=?e,"could not refresh notifications");
            false
        }
    };
    let keys: Vec<String> = if complete {
        sqlx::query_scalar("SELECT fingerprint FROM notifications WHERE resolved_at IS NULL AND kind IN ('key','refresh','apk','patches','store','update') AND fingerprint NOT LIKE 'applied:%' AND fingerprint!='desktop'").fetch_all(&s.db).await?
    } else {
        Vec::new()
    };
    for key in keys {
        if !active.contains(&key) {
            clear(s, &key).await?
        }
    }
    let resolved=sqlx::query("UPDATE notifications SET resolved_at=unixepoch(),read_at=unixepoch() WHERE resolved_at IS NULL AND ((kind='failure' AND fingerprint NOT IN (SELECT 'failure:'||id FROM profile)) OR (kind='signer' AND fingerprint NOT IN (SELECT 'signer:'||id FROM app)))").execute(&s.db).await?;
    let removed=sqlx::query("DELETE FROM notifications WHERE (attention=0 OR resolved_at IS NOT NULL) AND coalesce(resolved_at,updated_at)<unixepoch()-86400*?").bind(p.retention).execute(&s.db).await?;
    if resolved.rows_affected() + removed.rows_affected() > 0 {
        s.builds.send(Event::Notifications);
    }
    sqlx::query("DELETE FROM agent_audit_log WHERE created_at<unixepoch()-90*86400")
        .execute(&s.db)
        .await?;
    sqlx::query("DELETE FROM agent_rate WHERE window<unixepoch()/60-1")
        .execute(&s.db)
        .await?;
    Ok(())
}
pub async fn run(s: AppState) {
    let mut events = s.builds.subscribe();
    loop {
        if let Err(e) = reconcile(&s).await {
            tracing::warn!(error=?e,"notification refresh failed")
        }
        loop {
            tokio::select! {
            _=s.activity.notified()=>break,
            _=tokio::time::sleep(std::time::Duration::from_secs(3600))=>break,
            event=events.recv()=>match event{
            Ok(Event::Build{..})|Err(_)=>break,
            _=>{}
            }
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }
}
