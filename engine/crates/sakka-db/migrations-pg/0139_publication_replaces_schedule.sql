-- The schedule that a publication replaces, by its version. The publication ends
-- it when it has finished. Empty when no schedule waited, or only one of newer text.
ALTER TABLE post_publication_claims ADD COLUMN replaces_schedule BIGINT;

-- Publications that are not finished yet.
UPDATE post_publication_claims SET replaces_schedule = (
    SELECT s.version FROM post_document_schedules s
    JOIN publication_operations o ON o.id = post_publication_claims.operation_id
    WHERE s.post_id = post_publication_claims.post_id AND s.state = 'waiting'
      AND o.status IN ('queued', 'building') AND s.saved_revision <= o.revision);

-- A finished publication left the schedule of the same or older text waiting,
-- which would publish the post a second time. Only publications from the editor
-- count: text that came from a file has a higher number than a newer draft. An
-- unpublished or withdrawn post keeps its schedule.
UPDATE post_document_schedules SET state = 'cancelled'
WHERE state = 'waiting' AND EXISTS (
    SELECT 1 FROM post_document_heads h
    JOIN post_document_versions live ON live.post_id = h.post_id AND live.version = h.live_version
    JOIN post_document_versions v ON v.post_id = h.post_id
    WHERE h.post_id = post_document_schedules.post_id AND live.draft = FALSE
      AND v.origin = 'editor' AND v.draft = FALSE
      AND post_document_schedules.saved_revision <= v.revision
      AND NOT EXISTS (SELECT 1 FROM post_public_retirements t WHERE t.post_id = h.post_id));
