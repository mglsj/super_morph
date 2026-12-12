-- Patch bundle sources (GitHub repos publishing .mpp releases).
CREATE TABLE patch_source (
    id              INTEGER PRIMARY KEY,
    name            TEXT    NOT NULL,
    repo            TEXT    NOT NULL UNIQUE,      -- "owner/name"
    official        INTEGER NOT NULL DEFAULT 0,
    prerelease      INTEGER NOT NULL DEFAULT 0,
    enabled         INTEGER NOT NULL DEFAULT 1,
    -- Base64 Ed25519 public key every bundle must be signed with. Preset for
    -- the official source; pinned on first fetch for others.
    pinned_signer   TEXT,
    -- Release the server builds with, and the newest one seen on GitHub.
    pinned_tag      TEXT,
    latest_tag      TEXT,
    last_checked_at INTEGER,
    last_error      TEXT,
    created_at      INTEGER NOT NULL
);

-- A downloaded bundle release and the metadata the helper read from it.
CREATE TABLE bundle (
    id          INTEGER PRIMARY KEY,
    source_id   INTEGER NOT NULL REFERENCES patch_source(id) ON DELETE CASCADE,
    tag         TEXT    NOT NULL,
    version     TEXT    NOT NULL,
    asset_name  TEXT    NOT NULL,
    file_key    TEXT    NOT NULL,
    sha256      TEXT    NOT NULL,
    size        INTEGER NOT NULL,
    signer      TEXT,
    metadata    TEXT    NOT NULL,                 -- helper JSON
    fetched_at  INTEGER NOT NULL,
    UNIQUE (source_id, tag)
);

-- Downloaded tool jars (morphe-desktop).
CREATE TABLE tool_version (
    id           INTEGER PRIMARY KEY,
    kind         TEXT    NOT NULL,
    version      TEXT    NOT NULL,
    path         TEXT    NOT NULL,
    active       INTEGER NOT NULL DEFAULT 0,
    installed_at INTEGER NOT NULL,
    UNIQUE (kind, version)
);

INSERT INTO patch_source (name, repo, official, pinned_signer, created_at)
VALUES ('Morphe', 'MorpheApp/morphe-patches', 1,
        'g8Ys9leTu2yeixojeR35HrNkK6eOSLpA6nNIizRutqI=', unixepoch());
