CREATE TABLE settings (
    key        TEXT PRIMARY KEY,
    value      TEXT    NOT NULL,
    updated_at INTEGER NOT NULL
);

-- Seed defaults. INSERT OR IGNORE so re-running migrations is always safe.
INSERT OR IGNORE INTO settings (key, value, updated_at) VALUES
    ('registration_open', 'false', 0),
    ('default_role',      'author', 0),
    ('invite_ttl_hours',  '72', 0);
