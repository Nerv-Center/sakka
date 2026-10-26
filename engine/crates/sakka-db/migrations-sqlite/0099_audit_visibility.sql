-- Legacy content records lack an ownership snapshot and remain restricted.
ALTER TABLE audit_log ADD COLUMN scope_key TEXT NOT NULL DEFAULT '*';
UPDATE audit_log SET scope_key='' WHERE resource_type IN ('user','settings','lib','theme','git_remote')
 OR (resource_type IS NULL AND action LIKE 'user.%');
CREATE INDEX audit_log_scope ON audit_log(scope_key,created_at,id);
