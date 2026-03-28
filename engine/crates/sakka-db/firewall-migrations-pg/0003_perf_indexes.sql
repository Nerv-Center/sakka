-- Performance: index connection_log.last_seen for firewall dashboard sorting
CREATE INDEX IF NOT EXISTS connection_log_last_seen ON connection_log(last_seen DESC);
