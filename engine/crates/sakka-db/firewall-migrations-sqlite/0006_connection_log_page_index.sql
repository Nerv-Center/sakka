DROP INDEX connection_log_last_seen;
CREATE INDEX connection_log_last_seen_id ON connection_log (last_seen, id);
