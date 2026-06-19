ALTER TABLE convert_jobs RENAME TO baitai_jobs;
DROP INDEX IF EXISTS idx_convert_jobs_status;
CREATE INDEX idx_baitai_jobs_status ON baitai_jobs(status, created_at);
