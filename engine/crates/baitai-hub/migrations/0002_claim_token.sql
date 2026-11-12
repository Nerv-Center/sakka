-- A worker key can be shared by multiple processes. Rotate this token on each
-- claim so a stale process cannot finish a later claim under the same key.
ALTER TABLE baitai_jobs ADD COLUMN claim_token TEXT;
