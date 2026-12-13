-- Step 6: the F-Droid repo and Obtainium feed.

-- Whether the profile's builds go into the F-Droid repo. One profile per
-- app at most; the app's first profile to start with.
ALTER TABLE profile ADD publish INTEGER NOT NULL DEFAULT 0;
UPDATE profile SET publish = 1 WHERE id IN (SELECT MIN(id) FROM profile GROUP BY app_id);

-- The finished APK: its version code (raised for each rebuild of the same
-- app version, so app stores offer it as an update) and what the repo
-- index says about it (JSON: package, versions, SDKs, permissions, ABIs, signers).
ALTER TABLE build ADD version_code INTEGER;
ALTER TABLE build ADD built_apk TEXT;
