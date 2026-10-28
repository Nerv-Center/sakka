-- Keep the existing notification and advance a durable generation in its rule transaction.
CREATE TABLE firewall_revision (
    id BIGINT PRIMARY KEY CHECK (id = 1),
    revision BIGINT NOT NULL DEFAULT 0
);
INSERT INTO firewall_revision (id, revision) VALUES (1, 0);

CREATE OR REPLACE FUNCTION notify_firewall_change() RETURNS TRIGGER AS $$
BEGIN
    UPDATE firewall_revision SET revision = revision + 1 WHERE id = 1;
    PERFORM pg_notify('firewall_changed', TG_TABLE_NAME);
    RETURN COALESCE(NEW, OLD);
END;
$$ LANGUAGE plpgsql;
