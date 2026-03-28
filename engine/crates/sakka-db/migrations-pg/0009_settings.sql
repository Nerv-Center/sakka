CREATE TABLE settings (
    key        TEXT   PRIMARY KEY,
    value      TEXT   NOT NULL,
    updated_at BIGINT NOT NULL
);

-- Seed defaults. ON CONFLICT DO NOTHING so re-running migrations is always safe.
INSERT INTO settings (key, value, updated_at) VALUES
    ('registration_open', 'false', 0),
    ('default_role',      'author', 0),
    ('invite_ttl_hours',  '72', 0)
ON CONFLICT DO NOTHING;
