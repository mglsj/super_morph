-- Set when a build failed for want of the original APK: the version it
-- needed, or '' when no version was known. The UI links to a mirror for it.
ALTER TABLE build ADD COLUMN missing_apk TEXT;
