-- Serialize first-admin creation. Existing installations are marked claimed;
-- a genuinely empty database leaves the singleton absent until bootstrap.
CREATE TABLE bootstrap_claim (
    id         INTEGER PRIMARY KEY CHECK (id = 1),
    claimed_at INTEGER NOT NULL
);

INSERT INTO bootstrap_claim (id, claimed_at)
SELECT 1, CAST(strftime('%s', 'now') AS INTEGER)
WHERE EXISTS (SELECT 1 FROM users);
