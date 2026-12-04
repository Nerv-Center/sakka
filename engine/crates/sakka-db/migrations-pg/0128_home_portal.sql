-- The instance home Portal: one draft row with a published snapshot.
CREATE TABLE home_portal (
 id BIGINT PRIMARY KEY CHECK(id=1),
 draft_json TEXT NOT NULL,
 revision BIGINT NOT NULL DEFAULT 1,
 published_json TEXT,
 published_revision BIGINT
);
CREATE TRIGGER public_home_portal_insert AFTER INSERT ON home_portal FOR EACH ROW WHEN (NEW.published_json IS NOT NULL) EXECUTE FUNCTION bump_public_build_revision();
CREATE TRIGGER public_home_portal_update AFTER UPDATE OF published_json ON home_portal FOR EACH ROW WHEN (OLD.published_json IS DISTINCT FROM NEW.published_json) EXECUTE FUNCTION bump_public_build_revision();
CREATE TRIGGER public_home_portal_delete AFTER DELETE ON home_portal FOR EACH ROW WHEN (OLD.published_json IS NOT NULL) EXECUTE FUNCTION bump_public_build_revision();
ALTER TABLE publication_operations DROP CONSTRAINT publication_operations_resource_kind_check;
ALTER TABLE publication_operations ADD CONSTRAINT publication_operations_resource_kind_check
 CHECK(resource_kind IN ('page','sidebar','space_portal','space_page','space_navigation','post','home_portal'));
