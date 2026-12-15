//! The single build worker: takes the oldest queued build, prepares a work
//! directory, runs morphe-desktop and stores the result.

use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use anyhow::{Context, bail};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::{
    Artifact, BuildPlan, BuildStatus, Event, PlannedBundle,
    plan::{self, FileUse, SourcePatches, VersionRules},
};
use crate::{
    AppState,
    apk_files::{self, ApkFileView, hash_file},
    morphe::{PatchReport, PatchRun},
    profiles::Abi,
    selection::{self, ProfileSelection},
    settings, signing,
    sources::pinned_bundles,
    storage::safe_name,
    stores::{NO_PLAY_ACCOUNT, RemoteVersion, Store},
    versions,
};

/// Marks builds a stopped server left running, then runs queued builds
/// forever. Spawn once.
pub async fn run(state: AppState) {
    if let Err(e) = sqlx::query(
        "UPDATE build SET status = ?, error = 'the server stopped during the build', finished_at = unixepoch()
         WHERE status = ?",
    )
    .bind(BuildStatus::Failed)
    .bind(BuildStatus::Running)
    .execute(&state.db)
    .await
    {
        tracing::error!(error = ?e, "could not reset interrupted builds");
    }
    loop {
        // Register interest before looking, so a build queued meanwhile isn't missed.
        let woken = state.builds.wake.notified();
        match next(&state).await {
            Ok(Some((id, profile_id))) => {
                run_one(&state, id, profile_id).await;
                if let Err(e) = super::retention::prune(&state).await {
                    tracing::error!(error = ?e, "deleting old builds");
                }
            }
            Ok(None) => woken.await,
            Err(e) => {
                tracing::error!(error = ?e, "build queue");
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            }
        }
    }
}

/// Claims the oldest queued build.
async fn next(state: &AppState) -> anyhow::Result<Option<(i64, i64)>> {
    Ok(sqlx::query_as(
        "UPDATE build SET status = ?1, started_at = unixepoch()
         WHERE id = (SELECT id FROM build WHERE status = ?2 ORDER BY id LIMIT 1)
         RETURNING id, profile_id",
    )
    .bind(BuildStatus::Running)
    .bind(BuildStatus::Queued)
    .fetch_optional(&state.db)
    .await?)
}

/// The build being run.
struct Job {
    state: AppState,
    id: i64,
    profile_id: i64,
    work: PathBuf,
    cancel: CancellationToken,
    lines: Arc<Mutex<Vec<String>>>,
}

impl Job {
    /// Appends to the build's log and sends the line to subscribers.
    fn log(&self, line: String) {
        let index = {
            let mut lines = self.lines.lock().unwrap();
            lines.push(line.clone());
            lines.len() - 1
        };
        self.state.builds.send(Event::BuildLog {
            id: self.id,
            index,
            line,
        });
    }

    /// Starts a step of the build: the lines after it, up to the next one,
    /// are its log. The page shows each step on its own, timed.
    fn phase(&self, name: &str) {
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        self.log(format!("{}{ms} {name}", super::PHASE_MARKER));
    }
}

/// What a finished build records.
#[derive(Default)]
struct Outcome {
    app_version: Option<String>,
    plan: Option<BuildPlan>,
    tool_version: Option<String>,
    report: Option<PatchReport>,
    artifact: Option<Artifact>,
    icon_key: Option<String>,
    missing_apk: Option<String>,
}

/// The build has no original APK to patch: none stored, none downloaded.
#[derive(Debug, thiserror::Error)]
#[error("{message}")]
struct MissingApk {
    /// Empty when no version was known.
    version: String,
    message: String,
}

impl MissingApk {
    fn error(version: Option<&str>, message: String) -> anyhow::Error {
        MissingApk {
            version: version.unwrap_or_default().to_string(),
            message,
        }
        .into()
    }
}

async fn run_one(state: &AppState, id: i64, profile_id: i64) {
    let (cancel, lines) = state.builds.start(id);
    state.builds.send(Event::Build {
        id,
        profile_id,
        status: BuildStatus::Running,
    });
    let job = Job {
        state: state.clone(),
        id,
        profile_id,
        work: state.config.builds_dir().join(id.to_string()),
        cancel,
        lines,
    };

    let mut outcome = Outcome::default();
    let result = build(&job, &mut outcome).await;
    let (status, error) = match &result {
        Ok(()) => (BuildStatus::Succeeded, None),
        Err(_) if job.cancel.is_cancelled() => (BuildStatus::Cancelled, None),
        Err(e) => {
            outcome.missing_apk = e.downcast_ref::<MissingApk>().map(|m| m.version.clone());
            (BuildStatus::Failed, Some(format!("{e:#}")))
        }
    };
    if let Some(e) = &error {
        job.log(format!("Build failed: {e}"));
    }

    if status != BuildStatus::Succeeded {
        super::delete_files(
            state,
            outcome
                .artifact
                .take()
                .map(|a| a.key)
                .into_iter()
                .chain(outcome.icon_key.take()),
        )
        .await;
    }
    // Store the log and result before the live log goes away, so a reader
    // always finds one of them.
    let text = job.lines.lock().unwrap().join("\n");
    let log_key = format!("logs/{id}.log");
    let log_key = match state.storage.put_bytes(&log_key, text.into_bytes()).await {
        Ok(()) => Some(log_key),
        Err(e) => {
            tracing::warn!(error = ?e, build = id, "could not store the build log");
            None
        }
    };
    let pending = [
        outcome.artifact.as_ref().map(|a| a.key.clone()),
        outcome.icon_key.clone(),
        log_key.clone(),
    ];
    if let Err(e) = finish(state, id, status, error, outcome, log_key).await {
        super::delete_files(state, pending.into_iter().flatten()).await;
        tracing::error!(error = ?e, build = id, "could not record the build result");
    }
    state.builds.stop();
    if let Err(e) = tokio::fs::remove_dir_all(&job.work).await
        && e.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(error = ?e, dir = %job.work.display(), "could not remove the build directory");
    }
    state.builds.send(Event::Build { id, profile_id, status });
}

async fn finish(
    state: &AppState,
    id: i64,
    status: BuildStatus,
    error: Option<String>,
    o: Outcome,
    log_key: Option<String>,
) -> anyhow::Result<()> {
    let (artifact_key, artifact_name) = o.artifact.map(|a| (a.key, a.name)).unzip();
    let res = sqlx::query(
        "UPDATE build SET status = ?, error = ?, app_version = ?, plan = ?, tool_version = ?, report = ?,
             artifact_key = ?, artifact_name = ?, log_key = ?, missing_apk = ?, finished_at = unixepoch()
         WHERE id = ?",
    )
    .bind(status)
    .bind(error)
    .bind(o.app_version)
    .bind(o.plan.map(|p| serde_json::to_string(&p)).transpose()?)
    .bind(o.tool_version)
    .bind(o.report.map(|r| serde_json::to_string(&r)).transpose()?)
    .bind(&artifact_key)
    .bind(artifact_name)
    .bind(&log_key)
    .bind(o.missing_apk)
    .bind(id)
    .execute(&state.db)
    .await?;
    if res.rows_affected() == 0 {
        // The profile was deleted during the build.
        super::delete_files(state, artifact_key.into_iter().chain(log_key).chain(o.icon_key)).await;
    }
    Ok(())
}

/// The APK the build asked for, else the newest stored APK of the target
/// version (the build's own for automatic builds, else the profile's),
/// else one downloaded from the app's stores. Recorded on the build at
/// once, with its fingerprint, so a rebuild uses the same APK.
/// `version code 707827137 (arm64-v8a) or 707827136 (armeabi-v7a)`.
fn wanted_builds(codes: &BTreeMap<String, i64>) -> String {
    let list: Vec<String> = codes
        .iter()
        .map(|(abi, code)| format!("{code} ({})", abi.to_ascii_lowercase().replace('_', "-")))
        .collect();
    let plural = if list.len() > 1 { "s" } else { "" };
    format!("version code{plural} {}", list.join(" or "))
}

async fn choose_apk(job: &Job, sel: &ProfileSelection) -> anyhow::Result<ApkFileView> {
    let db = &job.state.db;
    let (requested, queued_for): (Option<i64>, Option<String>) =
        sqlx::query_as("SELECT apk_file_id, target_version FROM build WHERE id = ?")
            .bind(job.id)
            .fetch_one(db)
            .await?;
    let target = queued_for.or_else(|| sel.target_version.clone());
    let apk = match requested {
        Some(apk_id) => apk_files::load(db, apk_id).await?,
        None => match apk_files::pick(
            db,
            sel.app.id,
            target.as_deref(),
            &plan::wanted_codes(sel, target.as_deref()),
        )
        .await?
        {
            Some(apk) => apk,
            None => download(job, sel, target.as_deref()).await?,
        },
    };
    let assigned = sqlx::query(
        "UPDATE build SET apk_file_id = ?1, app_version = ?2, fingerprint = ?3
        WHERE id = ?4 AND EXISTS (SELECT 1 FROM apk_file WHERE id = ?1 AND file_key = ?5)",
    )
    .bind(apk.id)
    .bind(&apk.version)
    .bind(super::fingerprint(&apk.version, sel, apk.version_code))
    .bind(job.id)
    .bind(&apk.file_key)
    .execute(db)
    .await?;
    if assigned.rows_affected() == 0 {
        bail!("the build or its APK was deleted");
    }
    if let Some(target) = &target
        && *target != apk.version
    {
        job.log(format!(
            "Note: the profile targets {target}, building the chosen {}",
            apk.version
        ));
    }
    Ok(apk)
}

/// Downloads `version` (or, with no target, the newest offered one) from
/// the app's stores, in order, and adds it to the app's APKs.
async fn download(job: &Job, sel: &ProfileSelection, version: Option<&str>) -> anyhow::Result<ApkFileView> {
    let state = &job.state;
    let app = &sel.app;
    let stores = app.apk_source.stores();
    let available = versions::Availability::load(&state.db, app).await?;
    let Some(version) = version.or_else(|| available.newest_offered()) else {
        return Err(MissingApk::error(None, "no APK has been uploaded".into()));
    };
    if stores.is_empty() {
        return Err(MissingApk::error(
            Some(version),
            format!("no APK of version {version} has been uploaded"),
        ));
    }
    let play = settings::play_account(&state.db, &state.secrets).await?;
    let dir = job.work.join("download");
    tokio::fs::create_dir_all(&dir).await?;
    let offered = available.offered.get(version);
    let mut failures = Vec::new();
    for &store in stores {
        let code = offered
            .and_then(|o| o.iter().find(|(s, _)| *s == store))
            .and_then(|(_, code)| *code);
        // Play has only its latest version, and needs its version code.
        if store == Store::Play && (code.is_none() || play.is_none()) {
            if play.is_none() && app.apk_source.requires_play() {
                failures.push(format!("Google Play: {NO_PLAY_ACCOUNT}"));
            } else if play.is_some() {
                failures.push(format!("Google Play: doesn't offer {version}"));
            }
            continue;
        }
        job.log(format!(
            "Downloading {} {version} from {}",
            app.package_name,
            store.label()
        ));
        let wanted = RemoteVersion {
            version: version.to_string(),
            version_code: code,
        };
        let fetched = tokio::select! {
            r = state.services.stores.download(store, &app.package_name, &wanted, play.as_ref(), &dir) => r,
            _ = job.cancel.cancelled() => bail!("cancelled"),
        };
        let path = match fetched {
            Ok(p) => p,
            Err(e) => {
                job.log(format!("{}: {e:#}", store.label()));
                failures.push(format!("{}: {e:#}", store.label()));
                continue;
            }
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let pinned = app.signer_sha256.is_some();
        let apk = match apk_files::add(state, app.id, &path, &name, store.into(), Some(version)).await {
            Ok(a) => a,
            // A bad file from one store; the next may have a good one.
            Err(e) => {
                let _ = tokio::fs::remove_file(&path).await;
                job.log(format!("{} gave a file that was refused: {e}", store.label()));
                failures.push(format!("{}: refused its file: {e}", store.label()));
                continue;
            }
        };
        job.log(format!(
            "Downloaded {name} ({:.1} MB), {}",
            apk.size as f64 / 1e6,
            if pinned {
                "signed with the app's pinned key"
            } else {
                "its signing key is now pinned"
            }
        ));
        return Ok(apk);
    }
    Err(MissingApk::error(
        Some(version),
        format!(
            "could not get {} {version}: {}. Upload it instead.",
            app.package_name,
            if failures.is_empty() {
                "no store offers it".to_string()
            } else {
                failures.join("; ")
            }
        ),
    ))
}

async fn build(job: &Job, outcome: &mut Outcome) -> anyhow::Result<()> {
    let state = &job.state;
    job.phase("Set up");
    let sel = selection::get(state, job.profile_id).await?;
    let package = sel.app.package_name.clone();
    job.log(format!(
        "Building {} ({package}), profile {}",
        sel.app.name, sel.profile.name
    ));

    job.phase("Get the APK");
    let apk = choose_apk(job, &sel).await?;
    job.log(match apk.version_code {
        Some(code) => format!("Using {} (version code {code})", apk.original_name),
        None => format!("Using {}", apk.original_name),
    });
    outcome.app_version = Some(apk.version.clone());

    job.phase("Choose patches");
    let rules = VersionRules {
        force: sel.profile.allow_force,
        allow_experimental: sel.profile.allow_experimental,
    };
    let sources: Vec<SourcePatches> = sel
        .sources
        .iter()
        .filter(|s| s.bundle_version.is_some())
        .map(|s| SourcePatches {
            source_id: s.source_id,
            patches: &s.resolved.patches,
        })
        .collect();
    if sources.is_empty() {
        bail!("none of the profile's patch sources has a downloaded bundle");
    }
    let planned = plan::plan(&sources, &package, &apk.version, apk.version_code, rules);
    for name in &planned.skipped {
        job.log(format!("Skipping {name}: not made for version {}", apk.version));
    }
    for name in &planned.skipped_experimental {
        job.log(format!(
            "Skipping {name}: version {} is experimental for it; allow experimental versions in the profile to apply it",
            apk.version
        ));
    }
    if !planned.missing_required.is_empty() {
        bail!("set the required options of: {}", planned.missing_required.join(", "));
    }
    if !planned.wrong_build.is_empty() {
        let wanted = wanted_builds(&planned.wanted_codes);
        let code = apk.version_code.unwrap_or_default();
        if planned.enabled.is_empty() {
            // The version is right but the build isn't: patching would change nothing.
            return Err(MissingApk::error(
                Some(&apk.version),
                format!(
                    "this {} {} has version code {code}, but the patches are made for {wanted}: another build of the same version. Get that build (APKMirror lists builds by version code) and upload it",
                    sel.app.name, apk.version
                ),
            ));
        }
        for name in &planned.wrong_build {
            job.log(format!("Skipping {name}: made for {wanted}, not version code {code}"));
        }
    }
    if planned.enabled.is_empty() {
        bail!("none of the selected patches applies to version {}", apk.version);
    }

    let pinned: HashMap<i64, _> = pinned_bundles(state)
        .await?
        .into_iter()
        .map(|b| (b.source_id, b))
        .collect();
    let mut bundles = Vec::new();
    for s in &sel.sources {
        let Some(version) = &s.bundle_version else { continue };
        let b = pinned
            .get(&s.source_id)
            .filter(|b| b.enabled && &b.version == version && Some(&b.sha256) == s.bundle_sha256.as_ref())
            .context("a patch source changed; try again")?;
        bundles.push((
            b.file_key.clone(),
            PlannedBundle {
                source_id: s.source_id,
                source_name: s.source_name.clone(),
                version: b.version.clone(),
                sha256: b.sha256.clone(),
            },
        ));
    }
    let abis = keep_abis(&sel.profile.abis);
    outcome.plan = Some(BuildPlan {
        apk_file_id: apk.id,
        apk_name: apk.original_name.clone(),
        apk_sha256: apk.sha256.clone(),
        bundles: bundles.iter().map(|(_, b)| b.clone()).collect(),
        patches: planned.enabled.clone(),
        skipped: [planned.skipped.clone(), planned.skipped_experimental.clone()].concat(),
        abis: abis.clone(),
        force: rules.force,
    });

    job.log(format!(
        "{} of {} selected patches apply",
        planned.enabled.len(),
        planned.enabled.len() + planned.skipped.len() + planned.skipped_experimental.len() + planned.wrong_build.len()
    ));

    job.phase("Prepare");
    // Lay out the work directory.
    let work = &job.work;
    if tokio::fs::try_exists(work).await? {
        tokio::fs::remove_dir_all(work).await?;
    }
    for dir in ["bundles", "files", "tmp"] {
        tokio::fs::create_dir_all(work.join(dir)).await?;
    }
    let ext = Path::new(&apk.file_key)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("apk");
    let input = work.join(format!("input.{ext}"));
    state
        .storage
        .get_to_file(&apk.file_key, &input)
        .await
        .context("reading the APK")?;
    let mut bundle_paths = Vec::new();
    for (i, (key, b)) in bundles.iter().enumerate() {
        let path = work.join("bundles").join(format!("{i}.mpp"));
        state
            .storage
            .get_to_file(key, &path)
            .await
            .with_context(|| format!("reading the {} bundle", b.source_name))?;
        bundle_paths.push(path);
    }
    let files = fetch_option_files(state, &sel, &planned.files, &work.join("files")).await?;
    let options_file = work.join("options.json");
    let options = plan::options_file(&sources, &planned.enabled, &files)?;
    tokio::fs::write(&options_file, serde_json::to_vec_pretty(&options)?).await?;

    let signing = signing::keystore(state, work, signing::Purpose::Apk).await?;
    let tool_version = state.services.patch_tool.version().await?;
    job.log(format!("morphe-desktop {tool_version}"));
    outcome.tool_version = Some(tool_version);

    let unsigned = work.join("unsigned.apk");
    let limits = settings::builds(&state.db, &state.config).await?;
    let run = PatchRun {
        apk: input,
        bundles: bundle_paths,
        options_file,
        keep_abis: abis,
        force: rules.force,
        work_dir: work.clone(),
        output: unsigned.clone(),
        memory: limits.java_memory.clone(),
        timeout: limits.timeout(),
    };
    job.phase("Patch");
    let (tx, mut rx) = mpsc::unbounded_channel();
    let patching = state.services.patch_tool.patch(&run, tx, job.cancel.clone());
    let forward = async {
        while let Some(line) = rx.recv().await {
            job.log(line);
        }
    };
    let (report, ()) = tokio::join!(patching, forward);
    let report = report?;
    outcome.report = Some(report.clone());
    if !report.success {
        bail!("{}", report.failure_reason.as_deref().unwrap_or("patching failed"));
    }
    if !tokio::fs::try_exists(&unsigned).await? {
        bail!("morphe-desktop reported success but wrote no APK");
    }
    // An unpatched copy of the app is not a build; the log above says why each was skipped.
    if report.applied_patches.is_empty() {
        bail!(
            "morphe-desktop applied none of the {} selected patches",
            planned.enabled.len()
        );
    }

    job.phase("Sign");
    let version_code = next_version_code(state, sel.app.id, &apk).await?;
    let output = work.join("out.apk");
    let built = state
        .services
        .patch_tool
        .finish(&unsigned, &output, version_code, &signing)
        .await?;
    match version_code {
        Some(code) => job.log(format!(
            "Version code {code} (raised from {}, so app stores offer this rebuild as an update)",
            apk.version_code.unwrap_or_default()
        )),
        None => job.log(format!("Version code {}", built.version_code)),
    }

    job.phase("Publish");
    let (sha256, size) = hash_file(&output).await?;
    let name = artifact_name(&sel, &apk.version);
    let key = format!("builds/{package}/{}/{name}", job.id);
    state.storage.put_file(&key, &output).await?;
    // Track each successful upload immediately so later failures can undo it.
    outcome.artifact = Some(Artifact {
        key,
        name: name.clone(),
    });
    if let Some(file) = &built.icon {
        let ext = Path::new(file).extension().and_then(|e| e.to_str()).unwrap_or("png");
        let icon_key = format!("builds/{package}/{}/icon.{ext}", job.id);
        state.storage.put_file(&icon_key, &work.join(file)).await?;
        outcome.icon_key = Some(icon_key);
    }
    let mut tx = state.db.begin().await?;
    let saved = sqlx::query(
        "UPDATE build SET sha256 = ?, size = ?, version_code = ?, built_apk = ?, icon_key = ? WHERE id = ?",
    )
    .bind(&sha256)
    .bind(size as i64)
    .bind(built.version_code)
    .bind(serde_json::to_string(&built)?)
    .bind(&outcome.icon_key)
    .bind(job.id)
    .execute(&mut *tx)
    .await?;
    if saved.rows_affected() == 0 {
        bail!("profile deleted during publication");
    }
    // Phones may have this code now; no later build goes below it.
    sqlx::query("UPDATE app SET top_version_code = MAX(COALESCE(top_version_code, 0), ?) WHERE id = ?")
        .bind(built.version_code)
        .bind(sel.app.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    job.log(format!(
        "Built {name} ({} applied, sha256 {sha256})",
        report.applied_patches.len()
    ));
    Ok(())
}

/// The version code for a build of `apk`: never lower than any earlier
/// build of the app (any profile, any version), so phones always see a new
/// build as an update: a rebuild with new patches, a switch of the
/// published profile, or an app whose next release bumps its code by less
/// than the rebuilds did. `None` keeps the APK's own code, when it is
/// already higher than everything built.
async fn next_version_code(state: &AppState, app_id: i64, apk: &ApkFileView) -> anyhow::Result<Option<i64>> {
    let Some(base) = apk.version_code else {
        return Ok(None);
    };
    let highest: Option<i64> = sqlx::query_scalar("SELECT top_version_code FROM app WHERE id = ?")
        .bind(app_id)
        .fetch_one(&state.db)
        .await?;
    // Android version codes are positive 32-bit numbers.
    Ok(highest
        .filter(|&h| h >= base)
        .map(|h| h + 1)
        .filter(|&c| c <= i64::from(i32::MAX)))
}

/// Architectures to keep; `None` keeps them all (also for an empty list,
/// which profile updates refuse).
fn keep_abis(abis: &[Abi]) -> Option<Vec<String>> {
    if abis.is_empty() || Abi::ALL.iter().all(|a| abis.contains(a)) {
        return None;
    }
    Some(abis.iter().map(|a| a.as_str().to_owned()).collect())
}

/// `YouTube-20.12.46-Default.apk`, keeping only safe characters.
fn artifact_name(sel: &ProfileSelection, version: &str) -> String {
    format!(
        "{}-{}-{}.apk",
        safe_name(&sel.app.name),
        safe_name(version),
        safe_name(&sel.profile.name)
    )
}

/// Downloads the option files a build uses into `dir`; returns each one's
/// local path (for folders, the directory the zip was unpacked into).
async fn fetch_option_files(
    state: &AppState,
    sel: &ProfileSelection,
    wanted: &BTreeMap<i64, FileUse>,
    dir: &Path,
) -> anyhow::Result<HashMap<i64, PathBuf>> {
    let mut out = HashMap::new();
    for (&id, &used) in wanted {
        let file = sel
            .files
            .iter()
            .find(|f| f.id == id)
            .context("an option refers to a deleted file")?;
        let key: String = sqlx::query_scalar("SELECT file_key FROM option_file WHERE id = ?")
            .bind(id)
            .fetch_one(&state.db)
            .await?;
        let path = dir.join(format!("{id}-{}", safe_name(&file.original_name)));
        state.storage.get_to_file(&key, &path).await?;
        let local = match used {
            FileUse::File => path,
            FileUse::Folder => {
                let folder = dir.join(id.to_string());
                let (zip, into) = (path, folder.clone());
                tokio::task::spawn_blocking(move || unzip(&zip, &into))
                    .await?
                    .with_context(|| format!("unpacking {}", file.original_name))?;
                folder
            }
        };
        out.insert(id, local);
    }
    Ok(out)
}

/// Unpacks `zip` into `dir`, refusing entries that would land outside it.
fn unzip(zip: &Path, dir: &Path) -> anyhow::Result<()> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(zip)?)?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(rel) = entry.enclosed_name() else {
            bail!("the zip has an entry with an unsafe path")
        };
        let dest = dir.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&dest)?;
        } else {
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::io::copy(&mut entry, &mut std::fs::File::create(&dest)?)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_all_abis_unless_some_are_unchecked() {
        assert_eq!(keep_abis(&Abi::ALL), None);
        assert_eq!(keep_abis(&[]), None);
        assert_eq!(
            keep_abis(&[Abi::Arm64V8a, Abi::X86]),
            Some(vec!["arm64-v8a".into(), "x86".into()])
        );
    }
}
