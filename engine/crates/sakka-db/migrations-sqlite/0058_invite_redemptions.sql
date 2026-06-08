-- Per-redemption log: who consumed which invitation, when, from where.
-- The invitations row only has use_count/used_at (a counter, no identity);
-- this answers "which account joined via this link" for multi-use invites.
-- ON DELETE CASCADE on token_hash so revoking/purging an invite cleans its log.
CREATE TABLE invite_redemptions (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    token_hash  TEXT    NOT NULL REFERENCES invitations(token_hash) ON DELETE CASCADE,
    user_id     INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    redeemed_at INTEGER NOT NULL,
    ip_addr     TEXT
);
CREATE INDEX invite_redemptions_token ON invite_redemptions(token_hash);
CREATE INDEX invite_redemptions_user  ON invite_redemptions(user_id);
