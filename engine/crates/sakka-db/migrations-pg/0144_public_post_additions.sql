ALTER TABLE public_build_state ADD COLUMN public_post_additions BIGINT NOT NULL DEFAULT 0
    CHECK (public_post_additions >= 0);

-- The insert transition table contains only inserted rows, even during an upsert.
-- Its one revision step earns credit only when every non-draft row qualifies.
CREATE OR REPLACE FUNCTION bump_public_posts_insert_revision() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF EXISTS (SELECT 1 FROM new_rows WHERE draft = FALSE) THEN
        UPDATE public_build_state
        SET revision = revision + 1,
            public_post_additions = public_post_additions + CASE WHEN NOT EXISTS (
                SELECT 1 FROM new_rows n
                WHERE n.draft = FALSE AND (
                    n.visibility <> 'public' OR n.publish_at IS NOT NULL
                    OR NOT EXISTS (
                        SELECT 1 FROM spaces s JOIN categories c ON c.space = s.slug
                        WHERE s.slug = n.space AND s.visibility = 'public' AND c.slug = n.category
                    )
                    OR EXISTS (
                        SELECT 1 FROM post_document_heads h
                        WHERE h.space = n.space AND h.category = n.category AND h.slug = n.slug
                    )
                    OR EXISTS (
                        SELECT 1 FROM post_route_reservations r
                        WHERE r.space = n.space AND r.category = n.category AND r.slug = n.slug
                    )
                )
            ) THEN 1 ELSE 0 END
        WHERE id = 1;
    END IF;
    RETURN NULL;
END;
$$;
