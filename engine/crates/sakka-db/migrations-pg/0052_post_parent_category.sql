-- Phase-2 hierarchy: rename + add parent_category for cross-category refs.
ALTER TABLE posts RENAME COLUMN parent TO parent_slug;
ALTER TABLE posts ADD COLUMN parent_category TEXT;

CREATE INDEX idx_posts_parent ON posts(space, parent_category, parent_slug);
