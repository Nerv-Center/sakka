-- The address of the post an event names, so a listing can check whether
-- the reader may still see that post. Slugs contain no '/', so a post
-- resource id is exactly space/category/slug.
ALTER TABLE audit_log ADD COLUMN post_space TEXT;
ALTER TABLE audit_log ADD COLUMN post_category TEXT;
ALTER TABLE audit_log ADD COLUMN post_slug TEXT;
UPDATE audit_log SET
    post_space = substr(resource_id, 1, instr(resource_id, '/') - 1),
    post_category = substr(substr(resource_id, instr(resource_id, '/') + 1), 1, instr(substr(resource_id, instr(resource_id, '/') + 1), '/') - 1),
    post_slug = substr(substr(resource_id, instr(resource_id, '/') + 1), instr(substr(resource_id, instr(resource_id, '/') + 1), '/') + 1)
WHERE resource_type = 'post' AND resource_id LIKE '%/%/%' AND resource_id NOT LIKE '%/%/%/%';
CREATE INDEX audit_log_post ON audit_log(post_space, post_category, post_slug);
