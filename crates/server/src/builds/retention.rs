//! Deletes old builds and the downloaded APKs no build needs any more.

use super::{BuildFiles, BuildStatus, delete_files};
use crate::{AppState, apk_files::ApkOrigin, repo, settings};

/// What a prune removed.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Pruned {
    pub builds: usize,
    pub apks: usize,
}

/// Keeps, per profile, the newest `keep_builds` builds, its latest
/// successful one (the downloads page) and, for a published profile, the
/// builds in the F-Droid repo. Then deletes downloaded APKs (not uploads)
/// that no remaining build uses. Run by the worker between builds, so no
/// APK is deleted while a build is about to use it.
pub async fn prune(state: &AppState) -> anyhow::Result<Pruned> {
    let keep = settings::builds(&state.db, &state.config).await?.keep_builds;
    if keep == 0 {
        return Ok(Pruned::default());
    }
    let old: Vec<BuildFiles> = sqlx::query_as(
        "SELECT b.id, b.artifact_key, b.log_key, b.icon_key FROM build b JOIN profile p ON p.id = b.profile_id
         WHERE b.status IN (?1, ?2, ?3)
           AND b.id NOT IN (SELECT id FROM build WHERE profile_id = b.profile_id ORDER BY id DESC LIMIT ?4)
           AND b.id IS NOT (SELECT MAX(id) FROM build WHERE profile_id = b.profile_id AND status = ?1)
           AND NOT (p.publish = 1 AND b.id IN (
               SELECT id FROM build WHERE profile_id = b.profile_id AND status = ?1
                 AND built_apk IS NOT NULL AND artifact_key IS NOT NULL ORDER BY id DESC LIMIT ?5))",
    )
    .bind(BuildStatus::Succeeded)
    .bind(BuildStatus::Failed)
    .bind(BuildStatus::Cancelled)
    .bind(i64::from(keep))
    .bind(repo::KEEP)
    .fetch_all(&state.db)
    .await?;
    let builds = old.len();
    for (id, ..) in &old {
        sqlx::query("DELETE FROM build WHERE id = ?")
            .bind(id)
            .execute(&state.db)
            .await?;
    }
    let keys: Vec<String> = old.into_iter().flat_map(|(_, a, l, i)| [a, l, i]).flatten().collect();
    delete_files(state, keys).await;

    let apks: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, file_key FROM apk_file f
         WHERE origin != ? AND NOT EXISTS (SELECT 1 FROM build WHERE apk_file_id = f.id)",
    )
    .bind(ApkOrigin::Upload)
    .fetch_all(&state.db)
    .await?;
    for (id, key) in &apks {
        sqlx::query("DELETE FROM apk_file WHERE id = ?")
            .bind(id)
            .execute(&state.db)
            .await?;
        if let Err(e) = state.storage.delete(key).await {
            tracing::warn!(error = ?e, key, "could not delete APK file");
        }
    }
    let pruned = Pruned {
        builds,
        apks: apks.len(),
    };
    if pruned != Pruned::default() {
        tracing::info!(builds = pruned.builds, apks = pruned.apks, "deleted old builds");
    }
    Ok(pruned)
}
