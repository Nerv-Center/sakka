-- Append-only event log for multi-user accountability.
-- user_id is nullable: system-generated events have no associated user.
-- detail holds a JSON blob for action-specific context.
CREATE TABLE audit_log (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id       INTEGER REFERENCES users(id) ON DELETE SET NULL,
    action        TEXT    NOT NULL,
    resource_type TEXT,
    resource_id   TEXT,
    detail        TEXT,               -- JSON
    ip_addr       TEXT,
    created_at    INTEGER NOT NULL
);
CREATE INDEX audit_log_user   ON audit_log(user_id);
CREATE INDEX audit_log_time   ON audit_log(created_at DESC);
CREATE INDEX audit_log_action ON audit_log(action);
