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
    file_mtime   INTEGER NOT NULL,
    PRIMARY KEY (space, category, slug)
);

CREATE INDEX posts_date ON posts(date DESC);
CREATE INDEX posts_space ON posts(space, category);

CREATE VIRTUAL TABLE posts_fts USING fts5(
    title, summary,
    content='posts', content_rowid='rowid'
);

CREATE TRIGGER posts_ai AFTER INSERT ON posts BEGIN
    INSERT INTO posts_fts(rowid, title, summary)
    VALUES (new.rowid, new.title, new.summary);
END;

CREATE TRIGGER posts_ad AFTER DELETE ON posts BEGIN
    INSERT INTO posts_fts(posts_fts, rowid, title, summary)
    VALUES ('delete', old.rowid, old.title, old.summary);
END;

CREATE TRIGGER posts_au AFTER UPDATE ON posts BEGIN
    INSERT INTO posts_fts(posts_fts, rowid, title, summary)
    VALUES ('delete', old.rowid, old.title, old.summary);
    INSERT INTO posts_fts(rowid, title, summary)
    VALUES (new.rowid, new.title, new.summary);
END;
