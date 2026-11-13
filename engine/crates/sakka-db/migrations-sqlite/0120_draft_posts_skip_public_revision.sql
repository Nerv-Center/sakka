-- Private draft index changes do not alter public build inputs.
DROP TRIGGER public_posts_insert;
DROP TRIGGER public_posts_update;
DROP TRIGGER public_posts_delete;
CREATE TRIGGER public_posts_insert AFTER INSERT ON posts
WHEN NEW.draft = FALSE
BEGIN UPDATE public_build_state SET revision=revision+1 WHERE id=1; END;
CREATE TRIGGER public_posts_update AFTER UPDATE ON posts
WHEN OLD.draft = FALSE OR NEW.draft = FALSE
BEGIN UPDATE public_build_state SET revision=revision+1 WHERE id=1; END;
CREATE TRIGGER public_posts_delete AFTER DELETE ON posts
WHEN OLD.draft = FALSE
BEGIN UPDATE public_build_state SET revision=revision+1 WHERE id=1; END;
