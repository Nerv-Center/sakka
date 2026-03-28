-- Manual allow/blocklist for the firewall.
-- Stored in a separate firewall database to keep security state
-- isolated from content data.

CREATE TABLE IF NOT EXISTS allowlist (
    id         BIGSERIAL PRIMARY KEY,
    ip         TEXT      NOT NULL,  -- IP address or CIDR range (e.g. "1.2.3.4" or "10.0.0.0/8")
    note       TEXT      NOT NULL DEFAULT '',
    created_at TIMESTAMP NOT NULL DEFAULT NOW()
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_allowlist_ip ON allowlist(ip);

CREATE TABLE IF NOT EXISTS blocklist (
    id         BIGSERIAL PRIMARY KEY,
    ip         TEXT      NOT NULL,  -- IP address or CIDR range
    reason     TEXT      NOT NULL DEFAULT '',  -- why this IP was blocked (admin note)
    created_at TIMESTAMP NOT NULL DEFAULT NOW()
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_blocklist_ip ON blocklist(ip);
