-- The address of the post an event names, so a listing can check whether
-- the reader may still see that post. Slugs contain no '/', so a post
-- resource id is exactly space/category/slug.
ALTER TABLE audit_log ADD COLUMN post_space TEXT;
ALTER TABLE audit_log ADD COLUMN post_category TEXT;
ALTER TABLE audit_log ADD COLUMN post_slug TEXT;
UPDATE audit_log SET
    post_space = split_part(resource_id, '/', 1),
    post_category = split_part(resource_id, '/', 2),
    post_slug = split_part(resource_id, '/', 3)
WHERE resource_type = 'post' AND resource_id LIKE '%/%/%' AND resource_id NOT LIKE '%/%/%/%';
CREATE INDEX audit_log_post ON audit_log(post_space, post_category, post_slug);
