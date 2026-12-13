-- Signing certificate (SHA-256 hex) every APK of the app must carry. Set by
-- the first upload or download; cleared by the admin to accept a new key.
ALTER TABLE app ADD COLUMN signer_sha256 TEXT;
-- When the app's store versions were last checked, and the error if it failed.
ALTER TABLE app ADD COLUMN checked_at INTEGER;
ALTER TABLE app ADD COLUMN check_error TEXT;

-- Where an APK came from ('upload', 'play', 'apkpure') and its signers (JSON).
ALTER TABLE apk_file ADD COLUMN origin TEXT NOT NULL DEFAULT 'upload';
ALTER TABLE apk_file ADD COLUMN signers TEXT NOT NULL DEFAULT '[]';

-- The version an automatic build was queued for, and what it was queued
-- against (version + bundle hashes), so the same change isn't rebuilt twice.
ALTER TABLE build ADD COLUMN target_version TEXT;
ALTER TABLE build ADD COLUMN fingerprint TEXT;

-- Versions the stores offered at the last check.
CREATE TABLE store_version (
    app_id       INTEGER NOT NULL REFERENCES app(id) ON DELETE CASCADE,
    store        TEXT    NOT NULL,
    version      TEXT    NOT NULL,
    version_code INTEGER,
    seen_at      INTEGER NOT NULL,
    PRIMARY KEY (app_id, store, version)
);
