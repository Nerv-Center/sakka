//! Counts the media and implication rows affected by tag-list edits.

use std::collections::HashSet;

use anyhow::Result;

use crate::content_references::Connection;

use super::ListId;

/// The media and implication rows affected by one tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Impact {
    /// Distinct visible media files carrying the tag.
    pub visible_items: u64,
    /// Distinct files in spaces outside the visible set carrying the tag.
    pub other_items: u64,
    /// Implication edges naming the tag on either side.
    pub implications: u64,
}

/// The media and tag rows affected by one list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ListImpact {
    /// Tags in the list.
    pub tags: u64,
    /// Distinct visible media files carrying a list tag.
    pub visible_items: u64,
    /// Distinct files in other spaces carrying a list tag.
    pub other_items: u64,
    /// Distinct other-space prefixes among those files.
    pub other_spaces: u64,
}

fn is_visible(filename: &str, visible: &HashSet<String>) -> bool {
    sakka_content::media_scope::scoped_prefix(filename).is_none_or(|space| visible.contains(space))
}

/// Counts a tag's distinct visible and other-space media files and implications.
pub async fn tag_impact(
    conn: &mut Connection,
    tag: ribotag::TagId,
    visible: &HashSet<String>,
) -> Result<Impact> {
    let filenames: Vec<String> = sqlx::query_scalar(crate::sq(
        "SELECT filename FROM media_tags WHERE tag_id = $1",
    ))
    .bind(tag.0)
    .fetch_all(&mut *conn)
    .await?;
    let mut impact = Impact::default();
    for filename in &filenames {
        if is_visible(filename, visible) {
            impact.visible_items += 1;
        } else {
            impact.other_items += 1;
        }
    }
    let implications: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM list_tag_implications
         WHERE tag_id = $1 OR implies_tag_id = $1",
    ))
    .bind(tag.0)
    .fetch_one(&mut *conn)
    .await?;
    impact.implications = u64::try_from(implications)?;
    Ok(impact)
}

/// Counts a list's tags and distinct visible, other-space and space-prefix rows.
pub async fn list_impact(
    conn: &mut Connection,
    list: ListId,
    visible: &HashSet<String>,
) -> Result<ListImpact> {
    let tags: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM list_tags WHERE list_id = $1",
    ))
    .bind(list.0)
    .fetch_one(&mut *conn)
    .await?;
    let filenames: Vec<String> = sqlx::query_scalar(crate::sq(
        "SELECT DISTINCT filename FROM media_tags WHERE list_id = $1",
    ))
    .bind(list.0)
    .fetch_all(&mut *conn)
    .await?;
    let mut impact = ListImpact {
        tags: u64::try_from(tags)?,
        ..ListImpact::default()
    };
    let mut other_spaces = HashSet::new();
    for filename in &filenames {
        if is_visible(filename, visible) {
            impact.visible_items += 1;
        } else {
            impact.other_items += 1;
            if let Some(space) = sakka_content::media_scope::scoped_prefix(filename) {
                other_spaces.insert(space);
            }
        }
    }
    impact.other_spaces = other_spaces.len() as u64;
    Ok(impact)
}
