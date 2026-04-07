-- Git remotes: named repos with remote URLs (codename system).
CREATE TABLE git_remotes (
    codename    TEXT    PRIMARY KEY,
    remote_url  TEXT    NOT NULL,
    auth_method TEXT    NOT NULL DEFAULT 'none',
    username    TEXT    NOT NULL DEFAULT '',
    token       TEXT    NOT NULL DEFAULT '',
    created_at  BIGINT  NOT NULL DEFAULT (EXTRACT(EPOCH FROM NOW())::BIGINT),
    updated_at  BIGINT  NOT NULL DEFAULT (EXTRACT(EPOCH FROM NOW())::BIGINT)
);

ALTER TABLE spaces ADD COLUMN git_remote TEXT;
