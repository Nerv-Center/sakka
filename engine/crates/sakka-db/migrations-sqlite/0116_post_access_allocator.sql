-- Deleted posts must not release access bits still present in user masks.
CREATE TABLE post_access_allocator (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    next_bit INTEGER NOT NULL CHECK (next_bit >= 0)
);

INSERT INTO post_access_allocator (id, next_bit)
SELECT 1, MAX(
    COALESCE((SELECT MAX(bit_index) + 1 FROM posts), 0),
    COALESCE((SELECT MAX(LENGTH(post_access)) * 8 FROM users), 0)
);
