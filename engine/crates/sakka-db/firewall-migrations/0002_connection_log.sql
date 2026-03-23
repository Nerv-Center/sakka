-- Persistent connection log for blocked IPs (survives restarts).
-- Deduplicated by (ip, reason): same IP blocked for the same reason
-- increments hits + updates last_seen instead of creating a new row.

CREATE TABLE IF NOT EXISTS connection_log (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    ip         TEXT    NOT NULL,
    reason     TEXT    NOT NULL,  -- 'reputation', 'tor', 'vpn', 'geo'
    score      INTEGER,
    provider   TEXT    NOT NULL,
    country    TEXT,
    hits       INTEGER NOT NULL DEFAULT 1,
    first_seen TEXT    NOT NULL DEFAULT (datetime('now')),
    last_seen  TEXT    NOT NULL DEFAULT (datetime('now'))
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_connection_log_ip_reason
    ON connection_log (ip, reason);
