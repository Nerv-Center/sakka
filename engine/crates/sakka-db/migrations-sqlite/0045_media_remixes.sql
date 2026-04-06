CREATE TABLE IF NOT EXISTS media_remixes (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    filename   TEXT NOT NULL,
    label      TEXT NOT NULL DEFAULT '',
    transforms TEXT NOT NULL DEFAULT '{}',
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
