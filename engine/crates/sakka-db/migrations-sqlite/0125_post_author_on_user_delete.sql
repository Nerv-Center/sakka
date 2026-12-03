-- Deleting an account keeps the posts it authored and clears their author.
-- SQLite cannot change the posts.author_id foreign key in place, so a trigger
-- clears the reference before the users row goes.
CREATE TRIGGER users_delete_clears_post_author BEFORE DELETE ON users
BEGIN UPDATE posts SET author_id=NULL WHERE author_id=OLD.id; END;
