-- Attribute a control-plane job to the SUBMIT KEY that enqueued it, so a per-key
-- in-flight ceiling can bound queue/disk growth from a single (possibly leaked)
-- submit key. Kept SEPARATE from `created_by` (a Sakka USER id set by the upload
-- and admin-render paths): submit-key ids come from `baitai_api_keys`, a
-- different id space, so a shared column would let the per-user and per-key
-- quotas cross-count. Nullable + FK-free (additive; NULL when there is no
-- submit-key attribution, and keeps baitai standalone-friendly).
ALTER TABLE baitai_jobs ADD COLUMN created_by_key INTEGER;

-- The per-key ceiling COUNTs in-flight jobs by (created_by_key, status) on every
-- control-plane submit. Index it so that COUNT stays cheap even when the queue is
-- deep — the exact flood scenario the ceiling defends against.
CREATE INDEX idx_baitai_jobs_created_by_key ON baitai_jobs(created_by_key, status);
