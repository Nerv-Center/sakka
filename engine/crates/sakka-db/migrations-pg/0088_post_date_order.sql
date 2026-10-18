ALTER TABLE posts ADD COLUMN date_sort_seconds BIGINT;
ALTER TABLE posts ADD COLUMN date_sort_nanos INTEGER NOT NULL DEFAULT 0;
CREATE INDEX posts_publication_order ON posts(date_sort_seconds DESC NULLS LAST, date_sort_nanos DESC, space, category, slug);
CREATE INDEX posts_date_order_pending ON posts(space, category, slug) WHERE date_sort_seconds IS NULL;
