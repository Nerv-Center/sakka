-- Match the time and tie-breaker columns in log page ordering.
CREATE INDEX audit_log_time_id ON audit_log (created_at, id);
CREATE INDEX audit_log_checked_time_id ON audit_log (created_at, id) WHERE scope_key <> '';
CREATE INDEX honeypot_hits_last_seen_ip ON honeypot_hits (last_seen, ip COLLATE "C");
CREATE INDEX baitai_jobs_end_time_id ON baitai_jobs (COALESCE(completed_at, created_at), id);
-- Last, because it blocks readers until the migration commits.
DROP INDEX audit_log_time;
