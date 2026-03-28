CREATE TABLE posts (
    space        TEXT NOT NULL,
    category     TEXT NOT NULL,
    slug         TEXT NOT NULL,
    title        TEXT NOT NULL,
    date         TEXT NOT NULL,
    summary      TEXT,
    draft        INTEGER NOT NULL DEFAULT 0,
    sticky       INTEGER NOT NULL DEFAULT 0,
    visibility   TEXT NOT NULL DEFAULT 'public',
    publish_at   TEXT,
    content_type TEXT NOT NULL DEFAULT 'post',
    parent       TEXT,
    tags         TEXT NOT NULL DEFAULT '[]',
    file_mtime   BIGINT NOT NULL,
    search_vector TSVECTOR,
    PRIMARY KEY (space, category, slug)
);

CREATE INDEX posts_date   ON posts(date DESC);
CREATE INDEX posts_space  ON posts(space, category);
CREATE INDEX posts_search ON posts USING GIN(search_vector);

CREATE OR REPLACE FUNCTION posts_search_update() RETURNS TRIGGER AS $$
BEGIN
    NEW.search_vector := to_tsvector('simple',
        COALESCE(NEW.title, '') || ' ' || COALESCE(NEW.summary, ''));
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER posts_search_trigger
    BEFORE INSERT OR UPDATE ON posts
    FOR EACH ROW EXECUTE FUNCTION posts_search_update();
