ALTER TABLE public_build_state ADD COLUMN public_post_additions BIGINT NOT NULL DEFAULT 0
    CHECK (typeof(public_post_additions) = 'integer' AND public_post_additions >= 0);

-- SQLite advances the revision once for each inserted non-draft row.
DROP TRIGGER public_posts_insert;
CREATE TRIGGER public_posts_insert AFTER INSERT ON posts
WHEN NEW.draft = FALSE
BEGIN
    UPDATE public_build_state
    SET revision = revision + 1,
        public_post_additions = public_post_additions + CASE
            WHEN NEW.visibility = 'public' AND NEW.publish_at IS NULL
             AND EXISTS (
                 SELECT 1 FROM spaces s JOIN categories c ON c.space = s.slug
                 WHERE s.slug = NEW.space AND s.visibility = 'public' AND c.slug = NEW.category
             )
             AND NOT EXISTS (
                 SELECT 1 FROM post_document_heads h
                 WHERE h.space = NEW.space AND h.category = NEW.category AND h.slug = NEW.slug
             )
             AND NOT EXISTS (
                 SELECT 1 FROM post_route_reservations r
                 WHERE r.space = NEW.space AND r.category = NEW.category AND r.slug = NEW.slug
             )
            THEN 1 ELSE 0
        END
    WHERE id = 1;
END;
