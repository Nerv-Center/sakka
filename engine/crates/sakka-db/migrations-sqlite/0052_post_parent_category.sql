-- Wiki phase 2: hierarchical pages. The existing `parent` column already
-- holds the parent's slug (used by Frontmatter.parent for wiki ancestry).
-- Phase 2 renames it to `parent_slug` for clarity and adds `parent_category`
-- so parent references can cross categories within the same space.
ALTER TABLE posts RENAME COLUMN parent TO parent_slug;
ALTER TABLE posts ADD COLUMN parent_category TEXT;

CREATE INDEX idx_posts_parent ON posts(space, parent_category, parent_slug);
