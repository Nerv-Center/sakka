-- Investigation history has independent retention and no content bytes.
CREATE TABLE investigation_grants (
    id TEXT PRIMARY KEY,
    actor_user_id BIGINT REFERENCES users(id) ON DELETE SET NULL,
    actor_name TEXT NOT NULL,
    reference_json TEXT NOT NULL,
    canonical_reference TEXT NOT NULL,
    subject_key TEXT NOT NULL,
    scope_key TEXT,
    owner_space_key TEXT,
    identity TEXT NOT NULL CHECK(length(identity)>0),
    reason TEXT NOT NULL CHECK(length(reason) BETWEEN 20 AND 1000),
    created_at BIGINT NOT NULL,
    expires_at BIGINT NOT NULL CHECK(expires_at>created_at AND expires_at<=created_at+3600),
    ended_at BIGINT,
    end_reason TEXT CHECK(end_reason IN ('expired','revoked','changed')),
    end_actor_user_id BIGINT REFERENCES users(id) ON DELETE SET NULL,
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
    id BIGSERIAL PRIMARY KEY,
    grant_id TEXT NOT NULL REFERENCES investigation_grants(id) ON DELETE CASCADE,
    actor_user_id BIGINT REFERENCES users(id) ON DELETE SET NULL,
    actor_name TEXT,
    action TEXT NOT NULL CHECK(action IN ('requested','viewed','expired','revoked','changed')),
    created_at BIGINT NOT NULL
);
CREATE INDEX investigation_event_grant ON investigation_events(grant_id,action,id);
-- Address revisions retain tombstones through deletion and address reuse.
CREATE TABLE investigation_versions (key TEXT PRIMARY KEY, revision BIGINT NOT NULL);
INSERT INTO investigation_versions(key,revision) SELECT 'post:' || space || '/' || category || '/' || slug,1 FROM posts;
INSERT INTO investigation_versions(key,revision) SELECT 'space:' || slug,1 FROM spaces;
INSERT INTO investigation_versions(key,revision) SELECT 'media:' || filename,1 FROM media;

CREATE FUNCTION investigation_log_end() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF OLD.ended_at IS NULL AND NEW.ended_at IS NOT NULL THEN
        INSERT INTO investigation_events(grant_id,actor_user_id,actor_name,action,created_at)
        VALUES(NEW.id,NEW.end_actor_user_id,NEW.end_actor_name,NEW.end_reason,NEW.ended_at);
    END IF;
    RETURN NULL;
END; $$;
CREATE TRIGGER investigation_end_event AFTER UPDATE OF ended_at ON investigation_grants
FOR EACH ROW EXECUTE FUNCTION investigation_log_end();
CREATE FUNCTION investigation_invalidate() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE changed_at BIGINT;
BEGIN
    PERFORM id FROM investigation_grants
    WHERE ended_at IS NULL AND (subject_key=NEW.key OR scope_key=NEW.key)
    ORDER BY id FOR UPDATE;
    changed_at := floor(extract(epoch FROM clock_timestamp()));
    UPDATE investigation_grants SET
        ended_at=LEAST(expires_at,GREATEST(created_at,changed_at)),
        end_reason=CASE WHEN expires_at<=changed_at THEN 'expired' ELSE 'changed' END
    WHERE ended_at IS NULL AND (subject_key=NEW.key OR scope_key=NEW.key);
    RETURN NULL;
END; $$;
CREATE TRIGGER investigation_invalidate AFTER INSERT OR UPDATE ON investigation_versions
FOR EACH ROW EXECUTE FUNCTION investigation_invalidate();

CREATE FUNCTION investigation_revision_posts() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP <> 'INSERT' THEN
        INSERT INTO investigation_versions(key,revision) VALUES('post:' || OLD.space || '/' || OLD.category || '/' || OLD.slug,1)
        ON CONFLICT(key) DO UPDATE SET revision=investigation_versions.revision+1;
    END IF;
    IF TG_OP <> 'DELETE' THEN
        INSERT INTO investigation_versions(key,revision) VALUES('post:' || NEW.space || '/' || NEW.category || '/' || NEW.slug,1)
        ON CONFLICT(key) DO UPDATE SET revision=investigation_versions.revision+1;
    END IF;
    RETURN NULL;
END; $$;
CREATE TRIGGER investigation_posts_revision AFTER INSERT OR UPDATE OR DELETE ON posts
FOR EACH ROW EXECUTE FUNCTION investigation_revision_posts();

CREATE FUNCTION investigation_revision_spaces() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP <> 'INSERT' THEN
        INSERT INTO investigation_versions(key,revision) VALUES('space:' || OLD.slug,1)
        ON CONFLICT(key) DO UPDATE SET revision=investigation_versions.revision+1;
    END IF;
    IF TG_OP <> 'DELETE' THEN
        INSERT INTO investigation_versions(key,revision) VALUES('space:' || NEW.slug,1)
        ON CONFLICT(key) DO UPDATE SET revision=investigation_versions.revision+1;
    END IF;
    RETURN NULL;
END; $$;
CREATE TRIGGER investigation_spaces_revision AFTER INSERT OR UPDATE OR DELETE ON spaces
FOR EACH ROW EXECUTE FUNCTION investigation_revision_spaces();

CREATE FUNCTION investigation_revision_media() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP <> 'INSERT' THEN
        INSERT INTO investigation_versions(key,revision) VALUES('media:' || OLD.filename,1)
        ON CONFLICT(key) DO UPDATE SET revision=investigation_versions.revision+1;
    END IF;
    IF TG_OP <> 'DELETE' THEN
        INSERT INTO investigation_versions(key,revision) VALUES('media:' || NEW.filename,1)
        ON CONFLICT(key) DO UPDATE SET revision=investigation_versions.revision+1;
    END IF;
    RETURN NULL;
END; $$;
CREATE TRIGGER investigation_media_revision AFTER INSERT OR UPDATE OR DELETE ON media
FOR EACH ROW EXECUTE FUNCTION investigation_revision_media();
