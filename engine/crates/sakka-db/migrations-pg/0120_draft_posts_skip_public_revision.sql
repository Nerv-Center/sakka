-- Statement transition tables distinguish private drafts from public inputs.
DROP TRIGGER public_posts_change ON posts;

CREATE FUNCTION bump_public_posts_insert_revision() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 IF EXISTS(SELECT 1 FROM new_rows WHERE draft = FALSE) THEN
  UPDATE public_build_state SET revision=revision+1 WHERE id=1;
 END IF;
 RETURN NULL;
END;
$$;
CREATE FUNCTION bump_public_posts_update_revision() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 IF EXISTS(SELECT 1 FROM old_rows WHERE draft = FALSE)
 OR EXISTS(SELECT 1 FROM new_rows WHERE draft = FALSE) THEN
  UPDATE public_build_state SET revision=revision+1 WHERE id=1;
 END IF;
 RETURN NULL;
END;
$$;
CREATE FUNCTION bump_public_posts_delete_revision() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 IF EXISTS(SELECT 1 FROM old_rows WHERE draft = FALSE) THEN
  UPDATE public_build_state SET revision=revision+1 WHERE id=1;
 END IF;
 RETURN NULL;
END;
$$;

CREATE TRIGGER public_posts_insert AFTER INSERT ON posts
 REFERENCING NEW TABLE AS new_rows FOR EACH STATEMENT
 EXECUTE FUNCTION bump_public_posts_insert_revision();
CREATE TRIGGER public_posts_update AFTER UPDATE ON posts
 REFERENCING OLD TABLE AS old_rows NEW TABLE AS new_rows FOR EACH STATEMENT
 EXECUTE FUNCTION bump_public_posts_update_revision();
CREATE TRIGGER public_posts_delete AFTER DELETE ON posts
 REFERENCING OLD TABLE AS old_rows FOR EACH STATEMENT
 EXECUTE FUNCTION bump_public_posts_delete_revision();
