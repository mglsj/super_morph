-- An uploaded key may have its own password (encrypted, like `password`);
-- NULL when it is the keystore's.
ALTER TABLE keystore ADD COLUMN key_password TEXT;
-- The app icon taken from the built APK, for the F-Droid repo.
ALTER TABLE build ADD COLUMN icon_key TEXT;
-- Highest version code any build of the app was given: new builds go above
-- it even after the builds that had it are pruned or their profile deleted.
ALTER TABLE app ADD COLUMN top_version_code INTEGER;
UPDATE app SET top_version_code = (
    SELECT MAX(b.version_code) FROM build b JOIN profile p ON p.id = b.profile_id
    WHERE p.app_id = app.id AND b.status = 'succeeded');
