-- Investigation history has independent retention and no content bytes.
CREATE TABLE investigation_grants (
    id TEXT PRIMARY KEY,
    actor_user_id INTEGER REFERENCES users(id) ON DELETE SET NULL,
    actor_name TEXT NOT NULL,
    reference_json TEXT NOT NULL,
    canonical_reference TEXT NOT NULL,
    subject_key TEXT NOT NULL,
    scope_key TEXT,
    owner_space_key TEXT,
    identity TEXT NOT NULL CHECK(length(identity)>0),
    reason TEXT NOT NULL CHECK(length(reason) BETWEEN 20 AND 1000),
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL CHECK(expires_at>created_at AND expires_at<=created_at+3600),
    ended_at INTEGER,
    end_reason TEXT CHECK(end_reason IN ('expired','revoked','changed')),
    end_actor_user_id INTEGER REFERENCES users(id) ON DELETE SET NULL,
    end_actor_name TEXT,
    CHECK((ended_at IS NULL AND end_reason IS NULL) OR
          (ended_at IS NOT NULL AND end_reason IS NOT NULL AND ended_at>=created_at AND ended_at<=expires_at))
);
CREATE INDEX investigations_actor ON investigation_grants(actor_user_id,created_at,id);
CREATE INDEX investigations_owner ON investigation_grants(owner_space_key,created_at,id);
CREATE INDEX investigations_expiry ON investigation_grants(ended_at,expires_at);
CREATE INDEX investigations_subject ON investigation_grants(subject_key,ended_at);
CREATE INDEX investigations_scope ON investigation_grants(scope_key,ended_at);
CREATE TABLE investigation_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    grant_id TEXT NOT NULL REFERENCES investigation_grants(id) ON DELETE CASCADE,
    actor_user_id INTEGER REFERENCES users(id) ON DELETE SET NULL,
    actor_name TEXT,
    action TEXT NOT NULL CHECK(action IN ('requested','viewed','expired','revoked','changed')),
    created_at INTEGER NOT NULL
);
CREATE INDEX investigation_event_grant ON investigation_events(grant_id,action,id);
-- Address revisions retain tombstones through deletion and address reuse.
CREATE TABLE investigation_versions (key TEXT PRIMARY KEY, revision INTEGER NOT NULL);
INSERT INTO investigation_versions(key,revision) SELECT 'post:' || space || '/' || category || '/' || slug,1 FROM posts;
INSERT INTO investigation_versions(key,revision) SELECT 'space:' || slug,1 FROM spaces;
INSERT INTO investigation_versions(key,revision) SELECT 'media:' || filename,1 FROM media;

-- Ending access and its event are inseparable, including mutation invalidation.
CREATE TRIGGER investigation_end_event AFTER UPDATE OF ended_at ON investigation_grants
WHEN OLD.ended_at IS NULL AND NEW.ended_at IS NOT NULL BEGIN
    INSERT INTO investigation_events(grant_id,actor_user_id,actor_name,action,created_at)
    VALUES(NEW.id,NEW.end_actor_user_id,NEW.end_actor_name,NEW.end_reason,NEW.ended_at);
END;

CREATE TRIGGER investigation_invalidate_insert AFTER INSERT ON investigation_versions BEGIN
    UPDATE investigation_grants SET
        ended_at=MIN(expires_at,MAX(created_at,unixepoch())),
        end_reason=CASE WHEN expires_at<=unixepoch() THEN 'expired' ELSE 'changed' END
    WHERE ended_at IS NULL AND (subject_key=NEW.key OR scope_key=NEW.key);
END;

CREATE TRIGGER investigation_invalidate_update AFTER UPDATE ON investigation_versions BEGIN
    UPDATE investigation_grants SET
        ended_at=MIN(expires_at,MAX(created_at,unixepoch())),
        end_reason=CASE WHEN expires_at<=unixepoch() THEN 'expired' ELSE 'changed' END
    WHERE ended_at IS NULL AND (subject_key=NEW.key OR scope_key=NEW.key);
END;

CREATE TRIGGER investigation_posts_insert AFTER INSERT ON posts BEGIN
    INSERT INTO investigation_versions(key,revision) VALUES('post:' || NEW.space || '/' || NEW.category || '/' || NEW.slug,1)
    ON CONFLICT(key) DO UPDATE SET revision=investigation_versions.revision+1;
END;

CREATE TRIGGER investigation_posts_update AFTER UPDATE ON posts BEGIN
    INSERT INTO investigation_versions(key,revision) SELECT 'post:' || OLD.space || '/' || OLD.category || '/' || OLD.slug,1 WHERE ('post:' || OLD.space || '/' || OLD.category || '/' || OLD.slug) <> ('post:' || NEW.space || '/' || NEW.category || '/' || NEW.slug)
    ON CONFLICT(key) DO UPDATE SET revision=investigation_versions.revision+1;
    INSERT INTO investigation_versions(key,revision) VALUES('post:' || NEW.space || '/' || NEW.category || '/' || NEW.slug,1)
    ON CONFLICT(key) DO UPDATE SET revision=investigation_versions.revision+1;
END;

CREATE TRIGGER investigation_posts_delete AFTER DELETE ON posts BEGIN
    INSERT INTO investigation_versions(key,revision) SELECT 'post:' || OLD.space || '/' || OLD.category || '/' || OLD.slug,1
    ON CONFLICT(key) DO UPDATE SET revision=investigation_versions.revision+1;
END;

CREATE TRIGGER investigation_spaces_insert AFTER INSERT ON spaces BEGIN
    INSERT INTO investigation_versions(key,revision) VALUES('space:' || NEW.slug,1)
    ON CONFLICT(key) DO UPDATE SET revision=investigation_versions.revision+1;
END;

CREATE TRIGGER investigation_spaces_update AFTER UPDATE ON spaces BEGIN
    INSERT INTO investigation_versions(key,revision) SELECT 'space:' || OLD.slug,1 WHERE ('space:' || OLD.slug) <> ('space:' || NEW.slug)
    ON CONFLICT(key) DO UPDATE SET revision=investigation_versions.revision+1;
    INSERT INTO investigation_versions(key,revision) VALUES('space:' || NEW.slug,1)
    ON CONFLICT(key) DO UPDATE SET revision=investigation_versions.revision+1;
END;

CREATE TRIGGER investigation_spaces_delete AFTER DELETE ON spaces BEGIN
    INSERT INTO investigation_versions(key,revision) SELECT 'space:' || OLD.slug,1
    ON CONFLICT(key) DO UPDATE SET revision=investigation_versions.revision+1;
END;

CREATE TRIGGER investigation_media_insert AFTER INSERT ON media BEGIN
    INSERT INTO investigation_versions(key,revision) VALUES('media:' || NEW.filename,1)
    ON CONFLICT(key) DO UPDATE SET revision=investigation_versions.revision+1;
END;

CREATE TRIGGER investigation_media_update AFTER UPDATE ON media BEGIN
    INSERT INTO investigation_versions(key,revision) SELECT 'media:' || OLD.filename,1 WHERE ('media:' || OLD.filename) <> ('media:' || NEW.filename)
    ON CONFLICT(key) DO UPDATE SET revision=investigation_versions.revision+1;
    INSERT INTO investigation_versions(key,revision) VALUES('media:' || NEW.filename,1)
    ON CONFLICT(key) DO UPDATE SET revision=investigation_versions.revision+1;
END;

CREATE TRIGGER investigation_media_delete AFTER DELETE ON media BEGIN
    INSERT INTO investigation_versions(key,revision) SELECT 'media:' || OLD.filename,1
    ON CONFLICT(key) DO UPDATE SET revision=investigation_versions.revision+1;
END;
