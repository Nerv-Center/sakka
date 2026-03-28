-- LISTEN/NOTIFY trigger for instant firewall cache invalidation.

CREATE OR REPLACE FUNCTION notify_firewall_change() RETURNS TRIGGER AS $$
BEGIN
    PERFORM pg_notify('firewall_changed', TG_TABLE_NAME);
    RETURN COALESCE(NEW, OLD);
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER allowlist_notify
    AFTER INSERT OR UPDATE OR DELETE ON allowlist
    FOR EACH ROW EXECUTE FUNCTION notify_firewall_change();

CREATE TRIGGER blocklist_notify
    AFTER INSERT OR UPDATE OR DELETE ON blocklist
    FOR EACH ROW EXECUTE FUNCTION notify_firewall_change();
