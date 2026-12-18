use std::collections::{HashMap, HashSet};

use anyhow::anyhow;
use ribotag::{Alias, Group, GroupName, Implication, Kind, Name, OtherName, Snapshot, Tag, TagId};

use super::ListId;
use super::vocabulary::{EditError, IdMap};

pub(super) async fn write_in(
    tx: &mut crate::WriteTransaction,
    list: ListId,
    before: &Snapshot,
    after: &Snapshot,
) -> Result<IdMap, EditError> {
    let before_kinds: HashMap<i64, _> = before.kinds.iter().map(|row| (row.id.0, row)).collect();
    let before_groups: HashMap<i64, _> = before.groups.iter().map(|row| (row.id.0, row)).collect();
    let before_tags: HashMap<i64, _> = before.tags.iter().map(|row| (row.id.0, row)).collect();

    let after_kind_ids: HashSet<_> = after.kinds.iter().map(|row| row.id.0).collect();
    let after_group_ids: HashSet<_> = after.groups.iter().map(|row| row.id.0).collect();
    for kind in &before.kinds {
        if !after_kind_ids.contains(&kind.id.0) {
            return Err(EditError::Removed {
                what: "kind",
                id: kind.id.0,
            });
        }
    }
    for group in &before.groups {
        if !after_group_ids.contains(&group.id.0) {
            return Err(EditError::Removed {
                what: "group",
                id: group.id.0,
            });
        }
    }

    let mut ids = IdMap::default();
    for kind in after
        .kinds
        .iter()
        .filter(|kind| !before_kinds.contains_key(&kind.id.0))
    {
        let id: i64 = sqlx::query_scalar(crate::sq(
            "INSERT INTO tag_kinds (list_id, key, sort, cardinality, hue)
             VALUES ($1, $2, $3, $4, 'grey')
             RETURNING id",
        ))
        .bind(list.0)
        .bind(&kind.key)
        .bind(i64::from(kind.sort))
        .bind(kind.cardinality.as_str())
        .fetch_one(&mut ***tx)
        .await?;
        ids.kind_inserted(kind.id, ribotag::KindId(id));
    }
    for kind in &after.kinds {
        if let Some(before) = before_kinds.get(&kind.id.0) {
            let mapped = Kind {
                id: ids.kind(kind.id),
                key: kind.key.clone(),
                sort: kind.sort,
                cardinality: kind.cardinality,
            };
            if *before != &mapped {
                sqlx::query(crate::sq(
                    "UPDATE tag_kinds
                     SET key = $2, sort = $3, cardinality = $4
                     WHERE id = $1 AND list_id = $5",
                ))
                .bind(mapped.id.0)
                .bind(&mapped.key)
                .bind(i64::from(mapped.sort))
                .bind(mapped.cardinality.as_str())
                .bind(list.0)
                .execute(&mut ***tx)
                .await?;
            }
        }
    }

    let mut inserted_groups = HashSet::new();
    let mut pending: Vec<_> = after
        .groups
        .iter()
        .filter(|group| !before_groups.contains_key(&group.id.0))
        .collect();
    while !pending.is_empty() {
        let mut next = Vec::new();
        let mut inserted = false;
        for group in pending {
            let parent_ready = group.parent.is_none_or(|parent| {
                before_groups.contains_key(&parent.0) || inserted_groups.contains(&parent.0)
            });
            if !parent_ready {
                next.push(group);
                continue;
            }
            let parent_id = group.parent.map(|parent| ids.group(parent).0);
            let id: i64 = sqlx::query_scalar(crate::sq(
                "INSERT INTO tag_groups (list_id, kind_id, parent_id, key, sort)
                 VALUES ($1, $2, $3, $4, $5)
                 RETURNING id",
            ))
            .bind(list.0)
            .bind(ids.kind(group.kind).0)
            .bind(parent_id)
            .bind(&group.key)
            .bind(i64::from(group.sort))
            .fetch_one(&mut ***tx)
            .await?;
            ids.group_inserted(group.id, ribotag::GroupId(id));
            inserted_groups.insert(group.id.0);
            inserted = true;
        }
        if !inserted {
            return Err(EditError::Database(anyhow!(
                "tag group parents form a cycle"
            )));
        }
        pending = next;
    }
    for group in &after.groups {
        if let Some(before) = before_groups.get(&group.id.0) {
            let mapped = Group {
                id: ids.group(group.id),
                kind: ids.kind(group.kind),
                parent: group.parent.map(|parent| ids.group(parent)),
                key: group.key.clone(),
                sort: group.sort,
            };
            if *before != &mapped {
                sqlx::query(crate::sq(
                    "UPDATE tag_groups
                     SET kind_id = $2, parent_id = $3, key = $4, sort = $5
                     WHERE id = $1 AND list_id = $6",
                ))
                .bind(mapped.id.0)
                .bind(mapped.kind.0)
                .bind(mapped.parent.map(|parent| parent.0))
                .bind(&mapped.key)
                .bind(i64::from(mapped.sort))
                .bind(list.0)
                .execute(&mut ***tx)
                .await?;
            }
        }
    }

    let after_tag_ids: HashSet<_> = after.tags.iter().map(|tag| tag.id.0).collect();
    let removed_tags: HashSet<_> = before_tags
        .keys()
        .copied()
        .filter(|id| !after_tag_ids.contains(id))
        .collect();
    for id in &removed_tags {
        sqlx::query(crate::sq(
            "DELETE FROM list_tags WHERE id = $1 AND list_id = $2",
        ))
        .bind(*id)
        .bind(list.0)
        .execute(&mut ***tx)
        .await?;
    }
    for tag in after
        .tags
        .iter()
        .filter(|tag| !before_tags.contains_key(&tag.id.0))
    {
        let id: i64 = sqlx::query_scalar(crate::sq(
            "INSERT INTO list_tags
                (list_id, kind_id, group_id, group_origin, canonical)
             VALUES ($1, $2, $3, $4, $5)
             RETURNING id",
        ))
        .bind(list.0)
        .bind(ids.kind(tag.kind).0)
        .bind(ids.group(tag.group).0)
        .bind(tag.group_origin.as_str())
        .bind(&tag.canonical)
        .fetch_one(&mut ***tx)
        .await?;
        ids.tag_inserted(tag.id, TagId(id));
    }
    for tag in &after.tags {
        if let Some(before) = before_tags.get(&tag.id.0) {
            let mapped = Tag {
                id: ids.tag(tag.id),
                kind: ids.kind(tag.kind),
                group: ids.group(tag.group),
                group_origin: tag.group_origin,
                canonical: tag.canonical.clone(),
            };
            if *before != &mapped {
                sqlx::query(crate::sq(
                    "UPDATE list_tags
                     SET kind_id = $2, group_id = $3, group_origin = $4, canonical = $5
                     WHERE id = $1 AND list_id = $6",
                ))
                .bind(mapped.id.0)
                .bind(mapped.kind.0)
                .bind(mapped.group.0)
                .bind(mapped.group_origin.as_str())
                .bind(&mapped.canonical)
                .bind(list.0)
                .execute(&mut ***tx)
                .await?;
            }
        }
    }

    write_group_names(tx, before, after, &ids).await?;
    write_names(tx, before, after, &ids, &removed_tags).await?;
    write_other_names(tx, before, after, &ids, &removed_tags).await?;
    write_aliases(tx, list, before, after, &ids, &removed_tags).await?;
    write_implications(tx, before, after, &ids, &removed_tags).await?;
    Ok(ids)
}

async fn write_group_names(
    tx: &mut crate::WriteTransaction,
    before: &Snapshot,
    after: &Snapshot,
    ids: &IdMap,
) -> Result<(), EditError> {
    let before_by_key: HashMap<_, _> = before
        .group_names
        .iter()
        .map(|row| ((row.group.0, row.locale.clone()), row))
        .collect();
    let after_rows: Vec<_> = after
        .group_names
        .iter()
        .map(|row| GroupName {
            group: ids.group(row.group),
            locale: row.locale.clone(),
            name: row.name.clone(),
        })
        .collect();
    let after_by_key: HashMap<_, _> = after_rows
        .iter()
        .map(|row| ((row.group.0, row.locale.clone()), row))
        .collect();
    for row in before
        .group_names
        .iter()
        .filter(|row| !after_by_key.contains_key(&(row.group.0, row.locale.clone())))
    {
        sqlx::query(crate::sq(
            "DELETE FROM tag_group_names WHERE group_id = $1 AND locale = $2",
        ))
        .bind(row.group.0)
        .bind(&row.locale)
        .execute(&mut ***tx)
        .await?;
    }
    for row in &after_rows {
        let key = (row.group.0, row.locale.clone());
        if before_by_key.get(&key).is_some_and(|before| *before == row) {
            continue;
        }
        sqlx::query(crate::sq(
            "INSERT INTO tag_group_names (group_id, locale, name)
             VALUES ($1, $2, $3)
             ON CONFLICT (group_id, locale) DO UPDATE SET name = excluded.name",
        ))
        .bind(row.group.0)
        .bind(&row.locale)
        .bind(&row.name)
        .execute(&mut ***tx)
        .await?;
    }
    Ok(())
}

async fn write_names(
    tx: &mut crate::WriteTransaction,
    before: &Snapshot,
    after: &Snapshot,
    ids: &IdMap,
    removed_tags: &HashSet<i64>,
) -> Result<(), EditError> {
    let before_by_key: HashMap<_, _> = before
        .names
        .iter()
        .map(|row| ((row.tag.0, row.locale.clone()), row))
        .collect();
    let after_rows: Vec<_> = after
        .names
        .iter()
        .map(|row| Name {
            tag: ids.tag(row.tag),
            locale: row.locale.clone(),
            name: row.name.clone(),
            origin: row.origin,
        })
        .collect();
    let after_by_key: HashSet<_> = after_rows
        .iter()
        .map(|row| (row.tag.0, row.locale.clone()))
        .collect();
    for row in before.names.iter().filter(|row| {
        !removed_tags.contains(&row.tag.0)
            && !after_by_key.contains(&(row.tag.0, row.locale.clone()))
    }) {
        sqlx::query(crate::sq(
            "DELETE FROM list_tag_names WHERE tag_id = $1 AND locale = $2",
        ))
        .bind(row.tag.0)
        .bind(&row.locale)
        .execute(&mut ***tx)
        .await?;
    }
    for row in &after_rows {
        let key = (row.tag.0, row.locale.clone());
        if before_by_key.get(&key).is_some_and(|before| *before == row) {
            continue;
        }
        sqlx::query(crate::sq(
            "INSERT INTO list_tag_names (tag_id, locale, name, origin)
             VALUES ($1, $2, $3, $4)
             ON CONFLICT (tag_id, locale)
             DO UPDATE SET name = excluded.name, origin = excluded.origin",
        ))
        .bind(row.tag.0)
        .bind(&row.locale)
        .bind(&row.name)
        .bind(row.origin.as_str())
        .execute(&mut ***tx)
        .await?;
    }
    Ok(())
}

async fn write_other_names(
    tx: &mut crate::WriteTransaction,
    before: &Snapshot,
    after: &Snapshot,
    ids: &IdMap,
    removed_tags: &HashSet<i64>,
) -> Result<(), EditError> {
    let before_by_key: HashMap<_, _> = before
        .other_names
        .iter()
        .map(|row| ((row.tag.0, row.locale.clone(), row.name.clone()), row))
        .collect();
    let after_rows: Vec<_> = after
        .other_names
        .iter()
        .map(|row| OtherName {
            tag: ids.tag(row.tag),
            locale: row.locale.clone(),
            name: row.name.clone(),
            origin: row.origin,
        })
        .collect();
    let after_by_key: HashSet<_> = after_rows
        .iter()
        .map(|row| (row.tag.0, row.locale.clone(), row.name.clone()))
        .collect();
    for row in before.other_names.iter().filter(|row| {
        !removed_tags.contains(&row.tag.0)
            && !after_by_key.contains(&(row.tag.0, row.locale.clone(), row.name.clone()))
    }) {
        sqlx::query(crate::sq(
            "DELETE FROM list_tag_other_names
             WHERE tag_id = $1 AND locale = $2 AND name = $3",
        ))
        .bind(row.tag.0)
        .bind(&row.locale)
        .bind(&row.name)
        .execute(&mut ***tx)
        .await?;
    }
    for row in &after_rows {
        let key = (row.tag.0, row.locale.clone(), row.name.clone());
        if before_by_key.get(&key).is_some_and(|before| *before == row) {
            continue;
        }
        sqlx::query(crate::sq(
            "INSERT INTO list_tag_other_names (tag_id, locale, name, origin)
             VALUES ($1, $2, $3, $4)
             ON CONFLICT (tag_id, locale, name)
             DO UPDATE SET origin = excluded.origin",
        ))
        .bind(row.tag.0)
        .bind(&row.locale)
        .bind(&row.name)
        .bind(row.origin.as_str())
        .execute(&mut ***tx)
        .await?;
    }
    Ok(())
}

async fn write_aliases(
    tx: &mut crate::WriteTransaction,
    list: ListId,
    before: &Snapshot,
    after: &Snapshot,
    ids: &IdMap,
    removed_tags: &HashSet<i64>,
) -> Result<(), EditError> {
    let before_by_key: HashMap<_, _> = before
        .aliases
        .iter()
        .map(|row| ((row.scheme.clone(), row.key.clone()), row))
        .collect();
    let after_rows: Vec<_> = after
        .aliases
        .iter()
        .map(|row| Alias {
            scheme: row.scheme.clone(),
            key: row.key.clone(),
            tag: ids.tag(row.tag),
            origin: row.origin,
        })
        .collect();
    let after_by_key: HashSet<_> = after_rows
        .iter()
        .map(|row| (row.scheme.clone(), row.key.clone()))
        .collect();
    for row in before.aliases.iter().filter(|row| {
        !removed_tags.contains(&row.tag.0)
            && !after_by_key.contains(&(row.scheme.clone(), row.key.clone()))
    }) {
        sqlx::query(crate::sq(
            "DELETE FROM list_tag_aliases
             WHERE list_id = $1 AND scheme = $2 AND key = $3",
        ))
        .bind(list.0)
        .bind(&row.scheme)
        .bind(&row.key)
        .execute(&mut ***tx)
        .await?;
    }
    for row in &after_rows {
        let key = (row.scheme.clone(), row.key.clone());
        if before_by_key.get(&key).is_some_and(|before| *before == row) {
            continue;
        }
        sqlx::query(crate::sq(
            "INSERT INTO list_tag_aliases (list_id, scheme, key, tag_id, origin)
             VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (list_id, scheme, key)
             DO UPDATE SET tag_id = excluded.tag_id, origin = excluded.origin",
        ))
        .bind(list.0)
        .bind(&row.scheme)
        .bind(&row.key)
        .bind(row.tag.0)
        .bind(row.origin.as_str())
        .execute(&mut ***tx)
        .await?;
    }
    Ok(())
}

async fn write_implications(
    tx: &mut crate::WriteTransaction,
    before: &Snapshot,
    after: &Snapshot,
    ids: &IdMap,
    removed_tags: &HashSet<i64>,
) -> Result<(), EditError> {
    let before_by_key: HashSet<_> = before
        .implications
        .iter()
        .map(|row| (row.tag.0, row.implies.0))
        .collect();
    let after_rows: Vec<_> = after
        .implications
        .iter()
        .map(|row| Implication {
            tag: ids.tag(row.tag),
            implies: ids.tag(row.implies),
        })
        .collect();
    let after_by_key: HashSet<_> = after_rows
        .iter()
        .map(|row| (row.tag.0, row.implies.0))
        .collect();
    for row in before.implications.iter().filter(|row| {
        !removed_tags.contains(&row.tag.0)
            && !removed_tags.contains(&row.implies.0)
            && !after_by_key.contains(&(row.tag.0, row.implies.0))
    }) {
        sqlx::query(crate::sq(
            "DELETE FROM list_tag_implications
             WHERE tag_id = $1 AND implies_tag_id = $2",
        ))
        .bind(row.tag.0)
        .bind(row.implies.0)
        .execute(&mut ***tx)
        .await?;
    }
    for row in &after_rows {
        let key = (row.tag.0, row.implies.0);
        if before_by_key.contains(&key) {
            continue;
        }
        sqlx::query(crate::sq(
            "INSERT INTO list_tag_implications (tag_id, implies_tag_id)
             VALUES ($1, $2)
             ON CONFLICT DO NOTHING",
        ))
        .bind(row.tag.0)
        .bind(row.implies.0)
        .execute(&mut ***tx)
        .await?;
    }
    Ok(())
}
