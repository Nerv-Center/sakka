CREATE INDEX connection_log_last_seen_id ON connection_log (last_seen, id);
-- Last, because it blocks readers until the migration commits.
DROP INDEX connection_log_last_seen;
