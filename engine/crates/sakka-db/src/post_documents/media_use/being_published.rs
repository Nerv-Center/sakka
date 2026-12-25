//! Keeps a rename of a file and a publication of a post that names it apart. A
//! post that is being published keeps its texts until the build ends, and the
//! build publishes one of them, so the rename has to leave its files alone, and
//! no publication may start while the new name is on its way into the texts.

use crate::content_references::Connection;
use crate::permissions::is_write_role;
use crate::post_documents::DocumentError;
use crate::publications::posts::decode;
use crate::sq;
use std::collections::HashSet;

/// Whether `text` names the file `name`: in quotes, which is what a rename rewrites.
fn names_file(text: &str, name: &str) -> bool {
    text.contains(&format!("\"{name}\""))
}

/// The publication queue admits at most 64 operations, which bounds the texts
/// this reads. A live copy counts while readers can still get it: not after
/// its file was removed or the post was withdrawn.
const PUBLISHING: &str = "SELECT o.id,o.snapshot_json,s.space,v.raw_post \
    FROM publication_operations o \
    JOIN post_publication_resources r ON r.id=o.resource_id \
    JOIN post_document_heads h ON h.post_id=r.post_id \
    LEFT JOIN post_published_sources s ON s.post_id=h.post_id AND h.file_removed=FALSE \
    AND NOT EXISTS(SELECT 1 FROM post_public_retirements t WHERE t.post_id=h.post_id) \
    LEFT JOIN post_document_versions v ON v.post_id=s.post_id AND v.version=h.live_version \
    WHERE o.resource_kind='post' AND o.status IN ('queued','building') AND h.deleted_at IS NULL";

/// Those of `names` that a post with a queued or building publication names in
/// quotes, in the version being published or in its live copy. Only posts in
/// spaces where `user` has a write role count: a rename rewrites no others. A
/// queued version that cannot be read is left out, since no build can publish it.
pub async fn names_being_published(
    conn: &mut Connection,
    user: i64,
    names: &[String],
) -> Result<HashSet<String>, DocumentError> {
    let rows: Vec<(String, String, Option<String>, Option<String>)> =
        sqlx::query_as(PUBLISHING).fetch_all(&mut *conn).await?;
    if rows.is_empty() {
        return Ok(HashSet::new());
    }
    let roles: Vec<(String, String)> = sqlx::query_as(sq(
        "SELECT space_slug,role FROM space_permissions WHERE user_id=$1",
    ))
    .bind(user)
    .fetch_all(conn)
    .await?;
    let writable: HashSet<String> = roles
        .into_iter()
        .filter(|(_, role)| is_write_role(role))
        .map(|(space, _)| space)
        .collect();
    let mut texts = Vec::new();
    for (operation, snapshot, live_space, live) in rows {
        match decode(&snapshot) {
            Ok(input) => texts.push((input.location.space, input.envelope.raw().to_owned())),
            Err(error) => eprintln!(
                "WARNING: the post version queued by publication {operation} cannot be read: {}",
                error.cause()
            ),
        }
        texts.extend(live_space.zip(live));
    }
    texts.retain(|(space, _)| writable.contains(space));
    Ok(names
        .iter()
        .filter(|name| texts.iter().any(|(_, text)| names_file(text, name)))
        .cloned()
        .collect())
}

/// Refuse to publish `text` as the next version of `post` while a file that it
/// or the live copy names is among `renaming`. The live copy counts because it
/// stays when the build fails, and a rename skips a post that is being published.
pub(crate) async fn refuse_during_rename_in(
    tx: &mut crate::Transaction<'_>,
    post: &str,
    text: &str,
    renaming: &[String],
) -> Result<(), DocumentError> {
    if renaming.is_empty() {
        return Ok(());
    }
    let live: Option<String> =
        sqlx::query_scalar(sq("SELECT v.raw_post FROM post_document_heads h \
        JOIN post_published_sources s ON s.post_id=h.post_id \
        JOIN post_document_versions v ON v.post_id=h.post_id AND v.version=h.live_version \
        WHERE h.post_id=$1 AND h.file_removed=FALSE \
        AND NOT EXISTS(SELECT 1 FROM post_public_retirements t WHERE t.post_id=h.post_id)"))
        .bind(post)
        .fetch_optional(&mut **tx)
        .await?;
    let named = |name: &String| {
        names_file(text, name) || live.as_ref().is_some_and(|live| names_file(live, name))
    };
    if renaming.iter().any(named) {
        return Err(DocumentError::FileBeingRenamed);
    }
    Ok(())
}
