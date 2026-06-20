-- Attribute a job to the user who created it, for a per-user pending-job quota
-- that bounds queue/worker flooding. Nullable + FK-free (additive; a NULL
-- creator is fine for system/legacy jobs, and keeps baitai standalone-friendly).
ALTER TABLE baitai_jobs ADD COLUMN created_by INTEGER;

-- The per-user quota COUNTs in-flight jobs by (created_by, status) on every
-- upload. Index it so that COUNT stays cheap even when the queue is deep — the
-- exact flood scenario the quota defends against.
CREATE INDEX idx_baitai_jobs_created_by ON baitai_jobs(created_by, status);
