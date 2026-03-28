-- Composite index for audit_log resource lookups (list_for_resource query).
CREATE INDEX IF NOT EXISTS audit_log_resource_composite
    ON audit_log(resource_type, resource_id);
