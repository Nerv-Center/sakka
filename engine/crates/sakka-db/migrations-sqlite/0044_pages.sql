CREATE TABLE IF NOT EXISTS pages (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    slug       TEXT NOT NULL UNIQUE,
    title      TEXT NOT NULL,
    mode       TEXT NOT NULL DEFAULT 'block',
    body       TEXT NOT NULL DEFAULT '[]',
    layout     TEXT NOT NULL DEFAULT 'default',
    in_nav     INTEGER NOT NULL DEFAULT 0,
    nav_order  INTEGER NOT NULL DEFAULT 0,
    template   TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
