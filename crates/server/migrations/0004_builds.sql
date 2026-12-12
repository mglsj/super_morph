-- Original APKs (or split-APK bundles) to patch.
CREATE TABLE apk_file (
    id            INTEGER PRIMARY KEY,
    app_id        INTEGER NOT NULL REFERENCES app(id) ON DELETE CASCADE,
    version       TEXT    NOT NULL,
    version_code  INTEGER,
    min_sdk       INTEGER,
    architectures TEXT    NOT NULL,  -- JSON array, e.g. ["arm64-v8a"] or ["universal"]
    is_bundle     INTEGER NOT NULL,
    original_name TEXT    NOT NULL,
    file_key      TEXT    NOT NULL,
    sha256        TEXT    NOT NULL,
    size          INTEGER NOT NULL,
    uploaded_at   INTEGER NOT NULL,
    UNIQUE (app_id, sha256)
);

-- Signing keys. 'apk' signs every patched APK; 'fdroid' (step 6) the repo index.
CREATE TABLE keystore (
    id                 INTEGER PRIMARY KEY,
    purpose            TEXT    NOT NULL UNIQUE CHECK (purpose IN ('apk', 'fdroid')),
    file_key           TEXT    NOT NULL,
    alias              TEXT    NOT NULL,
    password           TEXT    NOT NULL,
    certificate_sha256 TEXT    NOT NULL,
    created_at         INTEGER NOT NULL,
    backed_up_at       INTEGER
);

-- A build of a profile: queued, run by the single worker, and its result.
CREATE TABLE build (
    id            INTEGER PRIMARY KEY,
    profile_id    INTEGER NOT NULL REFERENCES profile(id) ON DELETE CASCADE,
    trigger       TEXT    NOT NULL CHECK (trigger IN ('manual', 'rebuild', 'auto')),
    status        TEXT    NOT NULL CHECK (status IN ('queued', 'running', 'succeeded', 'failed', 'cancelled')),
    -- The APK asked for; NULL picks one for the target version when the build runs.
    apk_file_id   INTEGER REFERENCES apk_file(id) ON DELETE SET NULL,
    app_version   TEXT,
    -- What was built with: bundles, patches, options, ABIs (JSON).
    plan          TEXT,
    tool_version  TEXT,
    -- morphe-desktop's result file (JSON).
    report        TEXT,
    error         TEXT,
    artifact_key  TEXT,
    artifact_name TEXT,
    sha256        TEXT,
    size          INTEGER,
    log_key       TEXT,
    queued_at     INTEGER NOT NULL,
    started_at    INTEGER,
    finished_at   INTEGER
);
CREATE INDEX build_by_profile ON build (profile_id, id DESC);
CREATE INDEX build_by_status ON build (status, id);
-- One queued or running build per profile.
CREATE UNIQUE INDEX build_one_active ON build (profile_id) WHERE status IN ('queued', 'running');
