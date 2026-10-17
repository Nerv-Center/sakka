-- Match the 64-bit counters exposed by the firewall row API.
ALTER TABLE connection_log ALTER COLUMN score TYPE BIGINT;
ALTER TABLE connection_log ALTER COLUMN hits TYPE BIGINT;
