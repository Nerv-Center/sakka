-- Captured public posts participate in the same generation guard as other public inputs.
CREATE TRIGGER public_post_sources_change
 AFTER INSERT OR UPDATE OR DELETE ON post_published_sources
 FOR EACH STATEMENT EXECUTE FUNCTION bump_public_build_revision();
CREATE TRIGGER public_post_retirements_change
 AFTER INSERT OR DELETE ON post_public_retirements
 FOR EACH STATEMENT EXECUTE FUNCTION bump_public_build_revision();

-- Baselines are frozen public input. Ordinary draft revisions and locations are private.
CREATE TRIGGER public_post_baselines_insert AFTER INSERT ON post_document_heads
 FOR EACH ROW WHEN (NEW.legacy_baseline_revision IS NOT NULL)
 EXECUTE FUNCTION bump_public_build_revision();
CREATE TRIGGER public_post_baselines_update
 AFTER UPDATE OF legacy_baseline_revision,legacy_baseline_hash ON post_document_heads
 FOR EACH ROW WHEN ((OLD.legacy_baseline_revision,OLD.legacy_baseline_hash)
 IS DISTINCT FROM (NEW.legacy_baseline_revision,NEW.legacy_baseline_hash))
 EXECUTE FUNCTION bump_public_build_revision();
CREATE TRIGGER public_post_baselines_delete AFTER DELETE ON post_document_heads
 FOR EACH ROW WHEN (OLD.legacy_baseline_revision IS NOT NULL)
 EXECUTE FUNCTION bump_public_build_revision();
