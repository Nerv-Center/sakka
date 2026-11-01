-- Captured public posts participate in the same generation guard as other public inputs.
CREATE TRIGGER public_post_sources_insert AFTER INSERT ON post_published_sources
BEGIN UPDATE public_build_state SET revision=revision+1 WHERE id=1; END;
CREATE TRIGGER public_post_sources_update AFTER UPDATE ON post_published_sources
BEGIN UPDATE public_build_state SET revision=revision+1 WHERE id=1; END;
CREATE TRIGGER public_post_sources_delete AFTER DELETE ON post_published_sources
BEGIN UPDATE public_build_state SET revision=revision+1 WHERE id=1; END;
CREATE TRIGGER public_post_retirements_insert AFTER INSERT ON post_public_retirements
BEGIN UPDATE public_build_state SET revision=revision+1 WHERE id=1; END;
CREATE TRIGGER public_post_retirements_delete AFTER DELETE ON post_public_retirements
BEGIN UPDATE public_build_state SET revision=revision+1 WHERE id=1; END;

-- Baselines are frozen public input. Ordinary draft revisions and locations are private.
CREATE TRIGGER public_post_baselines_insert AFTER INSERT ON post_document_heads
WHEN NEW.legacy_baseline_revision IS NOT NULL
BEGIN UPDATE public_build_state SET revision=revision+1 WHERE id=1; END;
CREATE TRIGGER public_post_baselines_update
AFTER UPDATE OF legacy_baseline_revision,legacy_baseline_hash ON post_document_heads
WHEN OLD.legacy_baseline_revision IS NOT NEW.legacy_baseline_revision
 OR OLD.legacy_baseline_hash IS NOT NEW.legacy_baseline_hash
BEGIN UPDATE public_build_state SET revision=revision+1 WHERE id=1; END;
CREATE TRIGGER public_post_baselines_delete AFTER DELETE ON post_document_heads
WHEN OLD.legacy_baseline_revision IS NOT NULL
BEGIN UPDATE public_build_state SET revision=revision+1 WHERE id=1; END;
