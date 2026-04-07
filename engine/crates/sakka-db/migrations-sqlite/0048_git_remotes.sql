-- Git remotes: named repos with remote URLs (codename system).
-- Each codename is a git repo under .repos/{codename}/ that spaces
-- can be assigned to for per-repo content push.
CREATE TABLE git_remotes (
    codename    TEXT    PRIMARY KEY,
    remote_url  TEXT    NOT NULL,
    auth_method TEXT    NOT NULL DEFAULT 'none',
    username    TEXT    NOT NULL DEFAULT '',
    token       TEXT    NOT NULL DEFAULT '',
    created_at  INTEGER NOT NULL DEFAULT (unixepoch()),
    updated_at  INTEGER NOT NULL DEFAULT (unixepoch())
);

-- Assign spaces to codenames for per-repo git push.
-- NULL = local-only (no git tracking for push).
ALTER TABLE spaces ADD COLUMN git_remote TEXT;
