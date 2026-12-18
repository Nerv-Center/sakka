//! Attaches tag-list tags to media files and resolves their display values.

use std::collections::{HashMap, HashSet};

use ribotag::{Cardinality, KindId, TagId};

use crate::content_references::Connection;

use super::lists::lists_for_space;
use super::{EditError, KindHue, ListId};

/// A tag on a media file, with the display metadata needed by readers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaTag {
    /// The tag id.
    pub tag: ribotag::TagId,
    /// The tag's list id.
    pub list: ListId,
    /// The tag's kind id.
    pub kind: ribotag::KindId,
    /// The localized display name, or the canonical name as fallback.
    pub name: String,
    /// The kind's accent hue.
    pub hue: KindHue,
    /// The list icon.
    pub list_icon: String,
}

#[derive(Debug, sqlx::FromRow)]
struct MediaTagRow {
    tag_id: i64,
    list_id: i64,
    kind_id: i64,
    kind_sort: i64,
    name: String,
    hue: String,
    list_icon: String,
}

#[derive(sqlx::FromRow)]
struct AddedTag {
    id: i64,
    list_id: i64,
    kind_id: i64,
    cardinality: String,
}

/// Reads the tags visible through the lists usable for the file's space.
/// `locale` is normalised as tag writes normalise it; a tag without a name in
/// it shows its `en` name, then its canonical name.
pub async fn media_tags_for(
    conn: &mut Connection,
    filename: &str,
    locale: &str,
) -> Result<Vec<MediaTag>, sqlx::Error> {
    let locale = ribotag::normalize_locale(locale);
    let usable = lists_for_space(conn, sakka_content::media_scope::scoped_prefix(filename)).await?;
    let positions: HashMap<i64, usize> = usable
        .iter()
        .enumerate()
        .map(|(position, list)| (list.id.0, position))
        .collect();
    let rows = sqlx::query_as::<_, MediaTagRow>(crate::sq(
        "SELECT mt.tag_id, mt.list_id, t.kind_id, k.sort AS kind_sort,
                COALESCE(n.name, en.name, t.canonical) AS name,
                k.hue, l.icon AS list_icon
         FROM media_tags mt
         JOIN list_tags t ON t.id = mt.tag_id AND t.list_id = mt.list_id
         JOIN tag_kinds k ON k.id = t.kind_id AND k.list_id = t.list_id
         JOIN tag_lists l ON l.id = mt.list_id
         LEFT JOIN list_tag_names n
           ON n.tag_id = t.id AND n.locale = $2
         LEFT JOIN list_tag_names en
           ON en.tag_id = t.id AND en.locale = 'en'
         WHERE mt.filename = $1",
    ))
    .bind(filename)
    .bind(&locale)
    .fetch_all(&mut *conn)
    .await?;

    let mut sorted = Vec::new();
    for row in rows {
        let Some(&position) = positions.get(&row.list_id) else {
            continue;
        };
        let hue = KindHue::parse(&row.hue).ok_or_else(|| {
            sqlx::Error::Decode(
                anyhow::anyhow!("tag kind {} has invalid hue {:?}", row.kind_id, row.hue).into(),
            )
        })?;
        sorted.push((
            position,
            row.kind_sort,
            row.name.clone(),
            row.tag_id,
            MediaTag {
                tag: TagId(row.tag_id),
                list: ListId(row.list_id),
                kind: KindId(row.kind_id),
                name: row.name,
                hue,
                list_icon: row.list_icon,
            },
        ));
    }
    sorted.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(a.1.cmp(&b.1))
            .then(a.2.cmp(&b.2))
            .then(a.3.cmp(&b.3))
    });
    Ok(sorted.into_iter().map(|(_, _, _, _, tag)| tag).collect())
}

/// Adds and removes tags on one media file atomically. Reads only the added
/// tags' kinds and implications, never a whole list.
pub async fn set_media_tags_in(
    tx: &mut crate::WriteTransaction,
    filename: &str,
    add: &[ribotag::TagId],
    remove: &[ribotag::TagId],
    user: Option<i64>,
) -> Result<(), EditError> {
    #[cfg(feature = "postgres")]
    let lock_sql = "SELECT filename FROM media WHERE filename = $1 FOR NO KEY UPDATE";
    #[cfg(feature = "sqlite")]
    let lock_sql = "SELECT filename FROM media WHERE filename = $1";
    let found = sqlx::query_scalar::<_, String>(crate::sq(lock_sql))
        .bind(filename)
        .fetch_optional(&mut ***tx)
        .await?;
    let Some(_) = found else {
        return Err(EditError::UnknownMedia);
    };

    let mut tag_lists = HashMap::new();
    let mut first_tag_for_list = HashMap::new();
    for tag in remove.iter().chain(add.iter()) {
        let list =
            sqlx::query_scalar::<_, i64>(crate::sq("SELECT list_id FROM list_tags WHERE id = $1"))
                .bind(tag.0)
                .fetch_optional(&mut ***tx)
                .await?
                .ok_or(EditError::NotInList {
                    what: "tag",
                    id: tag.0,
                })?;
        tag_lists.insert(tag.0, ListId(list));
        first_tag_for_list.entry(list).or_insert(*tag);
    }

    #[cfg(feature = "postgres")]
    let list_lock_sql = "SELECT id FROM tag_lists WHERE id = $1 FOR SHARE";
    #[cfg(feature = "sqlite")]
    let list_lock_sql = "SELECT id FROM tag_lists WHERE id = $1";
    let mut lists_to_lock: Vec<i64> = tag_lists.values().map(|list| list.0).collect();
    lists_to_lock.sort_unstable();
    lists_to_lock.dedup();
    for list in lists_to_lock {
        let locked = sqlx::query_scalar::<_, i64>(crate::sq(list_lock_sql))
            .bind(list)
            .fetch_optional(&mut ***tx)
            .await?;
        if locked.is_none() {
            let Some(tag) = first_tag_for_list.get(&list).copied() else {
                return Err(EditError::Database(anyhow::anyhow!(
                    "tag list {list} was not tracked for a tag"
                )));
            };
            return Err(EditError::NotInList {
                what: "tag",
                id: tag.0,
            });
        }
    }

    let usable = lists_for_space(tx, sakka_content::media_scope::scoped_prefix(filename)).await?;
    let usable: HashSet<i64> = usable.into_iter().map(|list| list.id.0).collect();
    for tag in remove.iter().chain(add.iter()) {
        let list = tag_lists[&tag.0].0;
        if !usable.contains(&list) {
            return Err(EditError::ListNotUsed { list });
        }
    }

    let mut expanded = Vec::new();
    let mut seen = HashSet::new();
    let mut one_kind = HashMap::<(i64, KindId), TagId>::new();
    for tag in add {
        let added = sqlx::query_as::<_, AddedTag>(crate::sq(
            "SELECT t.id, t.list_id, t.kind_id, k.cardinality
             FROM list_tags t
             JOIN tag_kinds k ON k.id = t.kind_id AND k.list_id = t.list_id
             WHERE t.id = $1",
        ))
        .bind(tag.0)
        .fetch_optional(&mut ***tx)
        .await?
        .ok_or(EditError::NotInList {
            what: "tag",
            id: tag.0,
        })?;
        let implied = sqlx::query_as::<_, AddedTag>(crate::sq(
            "WITH RECURSIVE implied(id) AS (
                 SELECT implies_tag_id FROM list_tag_implications WHERE tag_id = $1
                 UNION
                 SELECT i.implies_tag_id
                 FROM list_tag_implications i
                 JOIN implied ON i.tag_id = implied.id
             )
             SELECT t.id, t.list_id, t.kind_id, k.cardinality
             FROM implied
             JOIN list_tags t ON t.id = implied.id
             JOIN tag_kinds k ON k.id = t.kind_id AND k.list_id = t.list_id
             WHERE implied.id <> $1
             ORDER BY t.id",
        ))
        .bind(tag.0)
        .fetch_all(&mut ***tx)
        .await?;
        let mut candidates = Vec::with_capacity(implied.len() + 1);
        candidates.push(added);
        candidates.extend(implied);
        for candidate in candidates {
            let cardinality = Cardinality::parse(&candidate.cardinality).ok_or_else(|| {
                EditError::Database(anyhow::anyhow!(
                    "tag_kinds row {} cardinality {:?} is invalid",
                    candidate.kind_id,
                    candidate.cardinality
                ))
            })?;
            let list = ListId(candidate.list_id);
            let kind = KindId(candidate.kind_id);
            let candidate = TagId(candidate.id);
            if cardinality == Cardinality::One {
                let key = (list.0, kind);
                if let Some(previous) = one_kind.insert(key, candidate)
                    && previous != candidate
                {
                    return Err(EditError::OneTagPerKind { kind: kind.0 });
                }
            }
            if seen.insert((list.0, candidate.0)) {
                expanded.push((candidate, list, kind, cardinality));
            }
        }
    }

    for tag in remove {
        sqlx::query(crate::sq(
            "DELETE FROM media_tags WHERE filename = $1 AND tag_id = $2",
        ))
        .bind(filename)
        .bind(tag.0)
        .execute(&mut ***tx)
        .await?;
    }
    for (tag, _list, kind, cardinality) in &expanded {
        if *cardinality == Cardinality::One {
            sqlx::query(crate::sq(
                "DELETE FROM media_tags
                 WHERE filename = $1 AND tag_id <> $2
                   AND tag_id IN (SELECT id FROM list_tags WHERE kind_id = $3)",
            ))
            .bind(filename)
            .bind(tag.0)
            .bind(kind.0)
            .execute(&mut ***tx)
            .await?;
        }
    }
    let now = sakka_content::dates::now_seconds();
    for (tag, list, _kind, _cardinality) in expanded {
        sqlx::query(crate::sq(
            "INSERT INTO media_tags (filename, tag_id, list_id, added_at, added_by)
             VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (filename, tag_id) DO NOTHING",
        ))
        .bind(filename)
        .bind(tag.0)
        .bind(list.0)
        .bind(now)
        .bind(user)
        .execute(&mut ***tx)
        .await?;
    }
    Ok(())
}
