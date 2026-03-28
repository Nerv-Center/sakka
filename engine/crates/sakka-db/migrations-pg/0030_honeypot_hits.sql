-- Honeypot trap: track IPs that followed the invisible trap link.
-- Any IP in this table is confirmed to be a bot (zero false-positive rate).
CREATE TABLE IF NOT EXISTS honeypot_hits (
    ip          TEXT    PRIMARY KEY,
    user_agent  TEXT    NOT NULL DEFAULT '',
    hits        INTEGER NOT NULL DEFAULT 1,
    first_seen  BIGINT  NOT NULL,
    last_seen   BIGINT  NOT NULL
);
