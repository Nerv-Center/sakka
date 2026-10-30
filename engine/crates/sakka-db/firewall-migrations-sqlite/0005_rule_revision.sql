-- Shared rule generation for immediate cross-process cache validation.
CREATE TABLE firewall_revision (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    revision BIGINT NOT NULL DEFAULT 0
);
INSERT INTO firewall_revision (id, revision) VALUES (1, 0);

CREATE TRIGGER allowlist_revision_insert AFTER INSERT ON allowlist
BEGIN UPDATE firewall_revision SET revision = revision + 1 WHERE id = 1; END;
CREATE TRIGGER allowlist_revision_update AFTER UPDATE ON allowlist
BEGIN UPDATE firewall_revision SET revision = revision + 1 WHERE id = 1; END;
CREATE TRIGGER allowlist_revision_delete AFTER DELETE ON allowlist
BEGIN UPDATE firewall_revision SET revision = revision + 1 WHERE id = 1; END;
CREATE TRIGGER blocklist_revision_insert AFTER INSERT ON blocklist
BEGIN UPDATE firewall_revision SET revision = revision + 1 WHERE id = 1; END;
CREATE TRIGGER blocklist_revision_update AFTER UPDATE ON blocklist
BEGIN UPDATE firewall_revision SET revision = revision + 1 WHERE id = 1; END;
CREATE TRIGGER blocklist_revision_delete AFTER DELETE ON blocklist
BEGIN UPDATE firewall_revision SET revision = revision + 1 WHERE id = 1; END;
