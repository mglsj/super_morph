-- Apps to patch, identified by Android package name.
CREATE TABLE app (
    id           INTEGER PRIMARY KEY,
    package_name TEXT    NOT NULL UNIQUE,
    name         TEXT    NOT NULL,
    icon_color   TEXT,
    apk_source   TEXT    NOT NULL DEFAULT 'upload',  -- 'upload' | 'play'
    created_at   INTEGER NOT NULL
);

-- A build of an app: which patches, options, version and ABIs.
CREATE TABLE profile (
    id                 INTEGER PRIMARY KEY,
    app_id             INTEGER NOT NULL REFERENCES app(id) ON DELETE CASCADE,
    name               TEXT    NOT NULL,
    enabled            INTEGER NOT NULL DEFAULT 1,
    version_mode       TEXT    NOT NULL DEFAULT 'recommended',  -- 'recommended' | 'pinned'
    pinned_version     TEXT,
    allow_experimental INTEGER NOT NULL DEFAULT 0,
    allow_force        INTEGER NOT NULL DEFAULT 0,
    abis               TEXT    NOT NULL DEFAULT '["arm64-v8a","armeabi-v7a","x86_64","x86"]',
    created_at         INTEGER NOT NULL,
    UNIQUE (app_id, name)
);

-- Patch sources a profile uses.
CREATE TABLE profile_source (
    profile_id INTEGER NOT NULL REFERENCES profile(id) ON DELETE CASCADE,
    source_id  INTEGER NOT NULL REFERENCES patch_source(id) ON DELETE CASCADE,
    PRIMARY KEY (profile_id, source_id)
);

-- Selected patches, per profile and source.
CREATE TABLE selected_patch (
    profile_id INTEGER NOT NULL REFERENCES profile(id) ON DELETE CASCADE,
    source_id  INTEGER NOT NULL REFERENCES patch_source(id) ON DELETE CASCADE,
    patch_name TEXT    NOT NULL,
    PRIMARY KEY (profile_id, source_id, patch_name)
);

-- Every patch the bundle offered when the selection was saved. A patch not
-- in here is new and gets its default; one in here but not selected was
-- turned off on purpose.
CREATE TABLE seen_patch (
    profile_id INTEGER NOT NULL REFERENCES profile(id) ON DELETE CASCADE,
    source_id  INTEGER NOT NULL REFERENCES patch_source(id) ON DELETE CASCADE,
    patch_name TEXT    NOT NULL,
    PRIMARY KEY (profile_id, source_id, patch_name)
);

-- Option values the user changed (JSON). Everything else uses the default.
CREATE TABLE option_value (
    profile_id INTEGER NOT NULL REFERENCES profile(id) ON DELETE CASCADE,
    source_id  INTEGER NOT NULL REFERENCES patch_source(id) ON DELETE CASCADE,
    patch_name TEXT    NOT NULL,
    key        TEXT    NOT NULL,
    value      TEXT    NOT NULL,
    PRIMARY KEY (profile_id, source_id, patch_name, key)
);

-- Files uploaded for file, image and folder options.
CREATE TABLE option_file (
    id            INTEGER PRIMARY KEY,
    profile_id    INTEGER NOT NULL REFERENCES profile(id) ON DELETE CASCADE,
    file_key      TEXT    NOT NULL,
    original_name TEXT    NOT NULL,
    sha256        TEXT    NOT NULL,
    size          INTEGER NOT NULL,
    created_at    INTEGER NOT NULL
);
