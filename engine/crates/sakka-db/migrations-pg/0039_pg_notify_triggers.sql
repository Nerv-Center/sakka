-- LISTEN/NOTIFY triggers for instant cache invalidation.
-- Each trigger fires pg_notify() when the relevant table is mutated,
-- so connected clients can refresh caches immediately instead of polling.

-- Settings changes -> settings_changed
CREATE OR REPLACE FUNCTION notify_settings_change() RETURNS TRIGGER AS $$
BEGIN
    PERFORM pg_notify('settings_changed', NEW.key);
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER settings_notify
    AFTER INSERT OR UPDATE ON settings
    FOR EACH ROW EXECUTE FUNCTION notify_settings_change();

-- Honeypot changes -> honeypot_changed
CREATE OR REPLACE FUNCTION notify_honeypot_change() RETURNS TRIGGER AS $$
BEGIN
    PERFORM pg_notify('honeypot_changed', '');
    RETURN COALESCE(NEW, OLD);
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER honeypot_notify
    AFTER INSERT OR DELETE ON honeypot_hits
    FOR EACH ROW EXECUTE FUNCTION notify_honeypot_change();
