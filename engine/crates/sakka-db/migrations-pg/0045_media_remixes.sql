CREATE TABLE IF NOT EXISTS media_remixes (
    id         SERIAL PRIMARY KEY,
    filename   TEXT NOT NULL,
    label      TEXT NOT NULL DEFAULT '',
    transforms TEXT NOT NULL DEFAULT '{}',
    created_at BIGINT NOT NULL,
    updated_at BIGINT NOT NULL
);
