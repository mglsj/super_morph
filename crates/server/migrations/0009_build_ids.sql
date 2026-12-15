-- A worker can still be finishing after its profile is deleted. Its id
-- names database rows, log streams and stored artifacts, so never reuse it.
CREATE TABLE build_new (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    profile_id     INTEGER NOT NULL REFERENCES profile(id) ON DELETE CASCADE,
    trigger        TEXT NOT NULL CHECK (trigger IN ('manual', 'rebuild', 'auto')),
    status         TEXT NOT NULL CHECK (status IN ('queued', 'running', 'succeeded', 'failed', 'cancelled')),
    apk_file_id    INTEGER REFERENCES apk_file(id) ON DELETE SET NULL,
    app_version    TEXT,
    plan           TEXT,
    tool_version   TEXT,
    report         TEXT,
    error          TEXT,
    artifact_key   TEXT,
    artifact_name  TEXT,
    sha256         TEXT,
    size           INTEGER,
    log_key        TEXT,
    queued_at      INTEGER NOT NULL,
    started_at     INTEGER,
    finished_at    INTEGER,
    target_version TEXT,
    fingerprint    TEXT,
    version_code   INTEGER,
    built_apk      TEXT,
    icon_key       TEXT,
    missing_apk    TEXT
);
INSERT INTO build_new SELECT * FROM build;
DROP TABLE build;
ALTER TABLE build_new RENAME TO build;
CREATE INDEX build_by_profile ON build (profile_id, id DESC);
CREATE INDEX build_by_status ON build (status, id);
CREATE UNIQUE INDEX build_one_active ON build (profile_id) WHERE status IN ('queued', 'running');
