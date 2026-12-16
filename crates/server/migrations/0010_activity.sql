CREATE TABLE notifications (
 id INTEGER PRIMARY KEY AUTOINCREMENT,
 fingerprint TEXT NOT NULL,
 kind TEXT NOT NULL,
 title TEXT NOT NULL,
 detail TEXT NOT NULL,
 href TEXT NOT NULL,
 attention INTEGER NOT NULL,
 created_at INTEGER NOT NULL DEFAULT (unixepoch()),
 updated_at INTEGER NOT NULL DEFAULT (unixepoch()),
 read_at INTEGER,
 dismissed_at INTEGER,
 resolved_at INTEGER
);
CREATE UNIQUE INDEX active_notification ON notifications(fingerprint) WHERE resolved_at IS NULL;
CREATE INDEX recent_notification ON notifications(updated_at DESC, id DESC);

CREATE TABLE notification_preferences (
 id INTEGER PRIMARY KEY CHECK(id=1),
 retention INTEGER NOT NULL DEFAULT 30,
 successes INTEGER NOT NULL DEFAULT 1,
 automatic INTEGER NOT NULL DEFAULT 1,
 updates INTEGER NOT NULL DEFAULT 1
);
INSERT INTO notification_preferences(id) VALUES(1);

-- Record completed builds in the same transaction as their result.
CREATE TRIGGER build_result AFTER UPDATE OF status ON build
WHEN new.status IN ('failed','succeeded') AND old.status <> new.status
BEGIN
 INSERT INTO notifications(fingerprint,kind,title,detail,href,attention)
 SELECT CASE WHEN new.status='failed' THEN 'failure:'||p.id ELSE 'success:'||new.id END,
 CASE WHEN new.status='failed' THEN 'failure'
      WHEN EXISTS (SELECT 1 FROM notifications WHERE fingerprint='failure:'||p.id AND resolved_at IS NULL) THEN 'recovery'
      ELSE 'success' END,
 a.name || CASE WHEN new.status='failed' THEN ' build failed'
      WHEN EXISTS (SELECT 1 FROM notifications WHERE fingerprint='failure:'||p.id AND resolved_at IS NULL) THEN ' builds recovered'
      ELSE ' build succeeded' END,
 p.name||' · Build #'||new.id||CASE WHEN new.missing_apk IS NOT NULL THEN ' · APK required' ELSE '' END,
 '/builds/'||new.id,new.status='failed'
 FROM profile p JOIN app a ON a.id=p.app_id
 WHERE p.id=new.profile_id AND (new.status='failed' OR (SELECT successes FROM notification_preferences)
 OR EXISTS (SELECT 1 FROM notifications WHERE fingerprint='failure:'||p.id AND resolved_at IS NULL))
 ON CONFLICT(fingerprint) WHERE resolved_at IS NULL DO UPDATE SET
 detail=excluded.detail,href=excluded.href,updated_at=unixepoch(),read_at=NULL,dismissed_at=NULL;
 UPDATE notifications SET resolved_at=unixepoch(),read_at=coalesce(read_at,unixepoch())
 WHERE fingerprint='failure:'||new.profile_id AND resolved_at IS NULL AND new.status='succeeded';
END;

-- At upgrade, surface the most recent unresolved failure for each profile.
INSERT INTO notifications(fingerprint,kind,title,detail,href,attention,created_at,updated_at)
SELECT 'failure:'||p.id,'failure',a.name||' build failed',p.name||' · Build #'||b.id,
       '/builds/'||b.id,1,coalesce(b.finished_at,b.queued_at),coalesce(b.finished_at,b.queued_at)
FROM profile p JOIN app a ON a.id=p.app_id JOIN build b ON b.id=(
    SELECT max(id) FROM build WHERE profile_id=p.id AND status IN ('failed','succeeded')
) WHERE b.status='failed';

-- Retention may prune a build before the notification history expires.
CREATE TRIGGER notification_build_removed AFTER DELETE ON build
BEGIN
 UPDATE notifications SET href='/builds',resolved_at=unixepoch(),read_at=coalesce(read_at,unixepoch())
 WHERE href='/builds/'||old.id AND resolved_at IS NULL;
END;

CREATE TABLE agent_credentials (
 id INTEGER PRIMARY KEY AUTOINCREMENT,
 name TEXT NOT NULL,
 digest TEXT NOT NULL UNIQUE,
 scopes TEXT NOT NULL,
 expires_at INTEGER NOT NULL,
 last_used INTEGER,
 revoked_at INTEGER
);
CREATE TABLE agent_audit_log (
 id INTEGER PRIMARY KEY AUTOINCREMENT,
 actor TEXT NOT NULL,
 tool TEXT NOT NULL,
 target INTEGER,
 result TEXT NOT NULL,
 created_at INTEGER NOT NULL DEFAULT (unixepoch())
);
CREATE TABLE agent_rate(actor TEXT PRIMARY KEY, window INTEGER NOT NULL, calls INTEGER NOT NULL);
CREATE TABLE agent_config (id INTEGER PRIMARY KEY CHECK(id=1),enabled INTEGER NOT NULL DEFAULT 0);
INSERT INTO agent_config(id) VALUES(1);
