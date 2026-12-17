//! Change detection: every few hours (and on demand) refresh the patch
//! sources, apply their updates, ask the stores which app versions they
//! offer, and queue a build for every profile whose target version or
//! bundles changed since its last build. A build that failed isn't retried
//! until something changes again.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::{sync::Notify, time::Instant};
use ts_rs::TS;

use crate::{
    AppState, apps, builds,
    error::{ApiError, ApiResult},
    selection, settings, sources,
    stores::{NO_PLAY_ACCOUNT, Store},
    versions::{self, Availability},
};

/// Coordinates checks: one at a time, and a wake-up for the scheduler.
#[derive(Default)]
pub struct Checks {
    running: tokio::sync::Mutex<()>,
    /// Wakes the scheduler when the settings change.
    pub wake: Notify,
    last: std::sync::Mutex<Option<Instant>>,
}

/// What one check did.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CheckReport {
    pub started_at: i64,
    pub finished_at: i64,
    /// "Source name tag" of each patch source moved to a new release.
    pub sources_updated: Vec<String>,
    /// Sources with an update waiting to be applied by hand.
    pub updates_available: Vec<String>,
    pub apps_checked: usize,
    pub builds_queued: Vec<i64>,
    pub errors: Vec<String>,
}

const LAST_CHECK: &str = "last_check";

pub async fn last_report(db: &sqlx::SqlitePool) -> ApiResult<Option<CheckReport>> {
    settings::read(db, LAST_CHECK).await
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

/// Runs a full check. 409 while another one runs.
pub async fn check(state: &AppState) -> ApiResult<CheckReport> {
    let _running = state
        .checks
        .running
        .try_lock()
        .map_err(|_| ApiError::Conflict("a check is already running"))?;
    *state.checks.last.lock().unwrap() = Some(Instant::now());
    let config = settings::automation(&state.db).await?;
    let mut report = CheckReport {
        started_at: now(),
        ..Default::default()
    };

    for s in sources::list(&state.db).await?.into_iter().filter(|s| s.enabled) {
        let refreshed = match sources::refresh(state, s.id).await {
            Ok(v) => v,
            Err(e) => {
                report.errors.push(format!("{}: {e}", s.name));
                continue;
            }
        };
        if !refreshed.update_available {
            continue;
        }
        let tag = refreshed.latest_tag.clone().unwrap_or_default();
        if !config.apply_source_updates {
            report.updates_available.push(format!("{} {tag}", s.name));
            continue;
        }
        match sources::apply_update(state, s.id).await {
            Ok(_) => report.sources_updated.push(format!("{} {tag}", s.name)),
            Err(e) => report.errors.push(format!("{} {tag}: {e}", s.name)),
        }
    }

    for app in apps::list_profiles(&state.db).await? {
        if !app.app.apk_source.stores().is_empty() {
            report.apps_checked += 1;
            match check_app(state, app.app.id).await {
                Ok(None) => {}
                Ok(Some(e)) => report.errors.push(format!("{}: {e}", app.app.name)),
                // Deleted since the list was read.
                Err(ApiError::NotFound) => continue,
                Err(e) => report.errors.push(format!("{}: {e}", app.app.name)),
            }
        }
        // Upload-only apps too: a new bundle release rebuilds them.
        if !config.auto_build {
            continue;
        }
        for profile in app.profiles.iter().filter(|p| p.enabled) {
            match auto_build(state, profile.id).await {
                Ok(Some(id)) => report.builds_queued.push(id),
                Ok(None) => {}
                Err(e) => report.errors.push(format!("{} / {}: {e}", app.app.name, profile.name)),
            }
        }
    }

    report.finished_at = now();
    settings::write(&state.db, LAST_CHECK, Some(&report)).await?;
    state.activity.notify_one();
    if let Err(e) = crate::notifications::checked(state, &report).await {
        tracing::warn!(error=?e,"report notification failed")
    }
    if state.config.desktop_jar.is_none()
        && let Ok(Ok(d)) = tokio::time::timeout(Duration::from_secs(8), state.desktop.status()).await
    {
        let _ = crate::notifications::desktop(state, &d).await;
    }
    Ok(report)
}

/// Asks the app's stores which versions they offer and records them.
/// Returns what went wrong, also recorded on the app.
pub async fn check_app(state: &AppState, app_id: i64) -> ApiResult<Option<String>> {
    let app = apps::load(&state.db, app_id).await?;
    let play = settings::play_account(&state.db, &state.secrets).await?;
    let mut errors = Vec::new();
    for &store in app.apk_source.stores() {
        if store == Store::Play && play.is_none() {
            if app.apk_source.requires_play() {
                errors.push(NO_PLAY_ACCOUNT.to_string());
            }
            versions::record_offered(&state.db, app.id, store, &[]).await?;
            continue;
        }
        match state
            .services
            .stores
            .versions(store, &app.package_name, play.as_ref())
            .await
        {
            Ok(found) => versions::record_offered(&state.db, app.id, store, &found).await?,
            Err(e) => errors.push(format!("{}: {e:#}", store.label())),
        }
    }
    let error = (!errors.is_empty()).then(|| errors.join("; "));
    sqlx::query("UPDATE app SET checked_at = unixepoch(), check_error = ? WHERE id = ?")
        .bind(&error)
        .bind(app.id)
        .execute(&state.db)
        .await?;
    Ok(error)
}

/// Queues a build if the profile's target can be had and differs (with
/// the bundles) from what its last build was made from.
async fn auto_build(state: &AppState, profile_id: i64) -> ApiResult<Option<i64>> {
    let sel = selection::get(state, profile_id).await?;
    if sel.sources.iter().all(|s| s.bundle_version.is_none()) {
        return Ok(None);
    }
    let available = Availability::load(&state.db, &sel.app).await?;
    let version = match &sel.target_version {
        Some(v) => v.clone(),
        // No version restrictions: the newest that can be had.
        None => match available.newest() {
            Some(v) => v.to_string(),
            None => return Ok(None),
        },
    };
    if !available.has(&version) {
        return Ok(None);
    }
    let wanted = builds::plan::wanted_codes(&sel, Some(&version));
    let code = if wanted.is_empty() {
        None
    } else {
        crate::apk_files::pick(&state.db, sel.app.id, Some(&version), &wanted)
            .await?
            .and_then(|apk| apk.version_code)
    };
    let fingerprint = builds::fingerprint(&version, &sel, code);
    if builds::last_fingerprint(&state.db, profile_id).await?.as_deref() == Some(fingerprint.as_str()) {
        return Ok(None);
    }
    match builds::enqueue_auto(state, profile_id, &version, &fingerprint).await {
        Ok(b) => Ok(Some(b.id)),
        // Already building; the next check looks again.
        Err(ApiError::Conflict(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Runs checks on the configured schedule, the first a minute after start.
/// Spawn once.
pub async fn run(state: AppState) {
    let start = Instant::now() + Duration::from_secs(60);
    loop {
        let hours = match settings::automation(&state.db).await {
            Ok(a) => a.check_every_hours,
            Err(e) => {
                tracing::warn!(error = %e, "could not read the automation settings");
                1
            }
        };
        if hours == 0 {
            state.checks.wake.notified().await;
            continue;
        }
        let interval = Duration::from_secs(u64::from(hours) * 3600);
        let last = *state.checks.last.lock().unwrap();
        let due = last.map_or(start, |l| l + interval);
        tokio::select! {
            _ = tokio::time::sleep_until(due) => {
                match check(&state).await {
                    Ok(r) => tracing::info!(
                        queued = r.builds_queued.len(),
                        updated = r.sources_updated.len(),
                        errors = r.errors.len(),
                        "update check finished"
                    ),
                    Err(ApiError::Conflict(_)) => {}
                    Err(e) => tracing::warn!(error = %e, "update check failed"),
                }
            }
            _ = state.checks.wake.notified() => {}
        }
    }
}
