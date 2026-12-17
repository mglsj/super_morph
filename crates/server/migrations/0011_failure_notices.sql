-- Pruning a failed build must not resolve its profile's failure: only a
-- successful build does. Point the notice at the profile's latest remaining
-- failure instead. Other notices about the build are resolved as before.
DROP TRIGGER notification_build_removed;
CREATE TRIGGER notification_build_removed AFTER DELETE ON build
BEGIN
 UPDATE notifications SET href=coalesce(
   '/builds/'||(SELECT max(id) FROM build WHERE profile_id=old.profile_id AND status='failed'),'/builds')
 WHERE href='/builds/'||old.id AND resolved_at IS NULL AND fingerprint='failure:'||old.profile_id;
 UPDATE notifications SET href='/builds',resolved_at=unixepoch(),read_at=coalesce(read_at,unixepoch())
 WHERE href='/builds/'||old.id AND resolved_at IS NULL;
END;
