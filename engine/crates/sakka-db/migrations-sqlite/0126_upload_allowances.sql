-- Per-account upload allowance overrides. No row: the site default applies.
-- NULL allowance_bytes: no limit for this account.
CREATE TABLE upload_allowances (
    user_id         INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    allowance_bytes INTEGER NULL
);
