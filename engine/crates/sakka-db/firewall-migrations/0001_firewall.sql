-- Manual allow/blocklist for the firewall.
-- Stored in a separate firewall.sqlite to keep security state
-- isolated from content data.

CREATE TABLE IF NOT EXISTS allowlist (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    ip       TEXT    NOT NULL,  -- IP address or CIDR range (e.g. "1.2.3.4" or "10.0.0.0/8")
    note     TEXT    NOT NULL DEFAULT '',
    created_at TEXT  NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_allowlist_ip ON allowlist(ip);

CREATE TABLE IF NOT EXISTS blocklist (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    ip       TEXT    NOT NULL,  -- IP address or CIDR range
    reason   TEXT    NOT NULL DEFAULT '',  -- why this IP was blocked (admin note)
    created_at TEXT  NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_blocklist_ip ON blocklist(ip);
