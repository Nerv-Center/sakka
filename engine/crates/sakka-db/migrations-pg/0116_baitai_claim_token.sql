-- A fresh token distinguishes lease claims even when workers share one API key.
ALTER TABLE baitai_jobs ADD COLUMN claim_token TEXT;
