-- The second factor each session and API token was admitted with. A token
-- takes the factor of the session that minted it. Rows from before this
-- migration record none: nobody proved one for them.
ALTER TABLE sessions ADD COLUMN second_factor TEXT NULL
    CHECK (second_factor IN ('totp', 'setup-token'));
ALTER TABLE api_tokens ADD COLUMN second_factor TEXT NULL
    CHECK (second_factor IN ('totp', 'setup-token'));

-- Who issued an invitation: a user, recorded in invited_by, or the instance
-- API token. A user invitation whose inviter is gone no longer admits anyone.
ALTER TABLE invitations ADD COLUMN issuer TEXT NOT NULL DEFAULT 'user'
    CHECK (issuer IN ('user', 'global-token'));
