//! Creation and editing of tag-list kinds.
//!
//! Every function locks the list first; on any error the caller drops the transaction.

use std::collections::HashSet;

use anyhow::anyhow;
use ribotag::{AssignedId, Cardinality, Change};

use super::rules::{check_locale, check_text, existing_kind, refuse_builtin};
use super::vocabulary::{edit_locked_list_in, lock_list};
use super::{EditError, ListId};

/// The accent colour assigned to a tag-list kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KindHue {
    /// The neutral hue.
    Grey,
    /// The blue hue.
    Blue,
    /// The violet hue.
    Violet,
    /// The pink hue.
    Pink,
    /// The red hue.
    Red,
    /// The amber hue.
    Amber,
    /// The green hue.
    Green,
    /// The teal hue.
    Teal,
}

impl KindHue {
    /// The order a new kind takes hues in.
    pub const ALL: [KindHue; 8] = [
        Self::Grey,
        Self::Blue,
        Self::Violet,
        Self::Pink,
        Self::Red,
        Self::Amber,
        Self::Green,
        Self::Teal,
    ];

    /// The database value for this hue.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Grey => "grey",
            Self::Blue => "blue",
            Self::Violet => "violet",
            Self::Pink => "pink",
            Self::Red => "red",
            Self::Amber => "amber",
            Self::Green => "green",
            Self::Teal => "teal",
        }
    }

    /// Parses a database hue value.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "grey" => Some(Self::Grey),
            "blue" => Some(Self::Blue),
            "violet" => Some(Self::Violet),
            "pink" => Some(Self::Pink),
            "red" => Some(Self::Red),
            "amber" => Some(Self::Amber),
            "green" => Some(Self::Green),
            "teal" => Some(Self::Teal),
            _ => None,
        }
    }
}

/// Fields that may be changed on an existing kind.
#[derive(Debug, Clone, Default)]
pub struct KindPatch {
    /// The display name in the requested locale.
    pub name: Option<String>,
    /// How many tags an item may carry from this kind.
    pub cardinality: Option<Cardinality>,
    /// The display hue.
    pub hue: Option<KindHue>,
}

#[derive(Debug, sqlx::FromRow)]
struct KindNameRow {
    name: String,
}

#[derive(Debug, sqlx::FromRow)]
struct KindMetaRow {
    key: String,
    sort: i64,
    hue: String,
}

#[derive(Debug, sqlx::FromRow)]
struct ExistingKindRow {
    key: String,
    sort: i64,
}

/// Creates a stable key from a kind's human name, adding a numeric suffix when
/// the normalized key is already taken.
pub fn kind_key(name: &str, taken: &HashSet<String>) -> String {
    let normalized = ribotag::normalize(name);
    let mut key = String::new();
    let mut separator = false;
    for character in normalized.chars() {
        if character.is_ascii_alphanumeric() {
            if separator && !key.is_empty() {
                key.push('_');
            }
            key.push(character.to_ascii_lowercase());
            separator = false;
        } else {
            separator = !key.is_empty();
        }
    }
    let key: String = key.chars().take(48).collect();
    let key = key.trim_end_matches('_').to_owned();
    let key = if key.is_empty() {
        "kind".to_owned()
    } else {
        key
    };
    if !taken.contains(&key) {
        return key;
    }
    for suffix in 2.. {
        let candidate = format!("{key}_{suffix}");
        if !taken.contains(&candidate) {
            return candidate;
        }
    }
    unreachable!("an integer suffix must eventually produce a free key")
}

fn hue_for(rows: &[KindMetaRow]) -> Result<KindHue, EditError> {
    let mut counts = [0_usize; 8];
    for row in rows {
        let Some(index) = KindHue::ALL
            .iter()
            .position(|hue| hue.as_str() == row.hue.as_str())
        else {
            return Err(EditError::Database(anyhow!(
                "tag kind {} has invalid hue {:?}",
                row.key,
                row.hue
            )));
        };
        counts[index] += 1;
    }
    if let Some((index, _)) = counts.iter().enumerate().find(|(_, count)| **count == 0) {
        return Ok(KindHue::ALL[index]);
    }
    let Some((index, _)) = counts.iter().enumerate().min_by_key(|(_, count)| **count) else {
        return Err(EditError::Database(anyhow!("no kind hues are available")));
    };
    Ok(KindHue::ALL[index])
}

/// The body of [`create_kind`], on a transaction the caller opened.
pub(crate) async fn create_kind_in(
    tx: &mut crate::WriteTransaction,
    list: ListId,
    name: &str,
    cardinality: Cardinality,
    locale: &str,
) -> Result<ribotag::KindId, EditError> {
    let locale = check_locale(locale)?;
    let name = check_text("kind name", name)?;
    lock_list(tx, list).await?;
    refuse_builtin(tx, list).await?;

    let names = sqlx::query_as::<_, KindNameRow>(crate::sq(
        "SELECT n.name
         FROM tag_kind_names n
         JOIN tag_kinds k ON k.id = n.kind_id
         WHERE k.list_id = $1 AND n.locale = $2",
    ))
    .bind(list.0)
    .bind(&locale)
    .fetch_all(&mut ***tx)
    .await?;
    if names
        .iter()
        .any(|row| ribotag::normalize(&row.name) == ribotag::normalize(&name))
    {
        return Err(EditError::NameTaken { name });
    }

    let rows = sqlx::query_as::<_, KindMetaRow>(crate::sq(
        "SELECT key, sort, hue FROM tag_kinds WHERE list_id = $1",
    ))
    .bind(list.0)
    .fetch_all(&mut ***tx)
    .await?;
    let keys: HashSet<String> = rows.iter().map(|row| row.key.clone()).collect();
    let key = kind_key(&name, &keys);
    let next_sort = rows
        .iter()
        .map(|row| row.sort)
        .max()
        .unwrap_or(-1)
        .checked_add(1)
        .ok_or_else(|| EditError::Database(anyhow!("kind sort overflow")))?;
    let sort = i32::try_from(next_sort)
        .map_err(|_| EditError::Database(anyhow!("kind sort {next_sort} does not fit in i32")))?;
    let hue = hue_for(&rows)?;

    let (memory_kind, ids) = edit_locked_list_in(tx, list, |session| {
        if session.vocabulary().kind_by_key(&key).is_some() {
            return Err(EditError::Database(anyhow!(
                "kind key {key} exists in list {}",
                list.0
            )));
        }
        let applied = session.apply(vec![Change::UpsertKind {
            key: key.clone(),
            sort,
            cardinality,
        }])?;
        match applied.assigned.first().copied().flatten() {
            Some(AssignedId::Kind(kind)) => Ok(kind),
            found => Err(EditError::Database(anyhow!(
                "Ribotag assigned {found:?} for a new kind"
            ))),
        }
    })
    .await?;
    let kind = ids.kind(memory_kind);
    sqlx::query(crate::sq("UPDATE tag_kinds SET hue = $1 WHERE id = $2"))
        .bind(hue.as_str())
        .bind(kind.0)
        .execute(&mut ***tx)
        .await?;
    sqlx::query(crate::sq(
        "INSERT INTO tag_kind_names (kind_id, locale, name) VALUES ($1, $2, $3)",
    ))
    .bind(kind.0)
    .bind(&locale)
    .bind(&name)
    .execute(&mut ***tx)
    .await?;
    Ok(kind)
}

/// Creates a kind and its name in one write transaction.
pub async fn create_kind(
    write: &mut crate::authorized::Authorized,
    list: ListId,
    name: &str,
    cardinality: Cardinality,
    locale: &str,
) -> Result<ribotag::KindId, EditError> {
    create_kind_in(write.tx(), list, name, cardinality, locale).await
}

/// The body of [`update_kind`], on a transaction the caller opened.
pub(crate) async fn update_kind_in(
    tx: &mut crate::WriteTransaction,
    list: ListId,
    kind: ribotag::KindId,
    patch: KindPatch,
    locale: &str,
) -> Result<(), EditError> {
    let locale = check_locale(locale)?;
    let KindPatch {
        name,
        cardinality,
        hue,
    } = patch;
    let name = name
        .map(|name| check_text("kind name", &name))
        .transpose()?;
    lock_list(tx, list).await?;
    refuse_builtin(tx, list).await?;
    let row = sqlx::query_as::<_, ExistingKindRow>(crate::sq(
        "SELECT key, sort FROM tag_kinds WHERE id = $1 AND list_id = $2",
    ))
    .bind(kind.0)
    .bind(list.0)
    .fetch_optional(&mut ***tx)
    .await?
    .ok_or(EditError::NotInList {
        what: "kind",
        id: kind.0,
    })?;
    if let Some(name) = name {
        let names = sqlx::query_as::<_, KindNameRow>(crate::sq(
            "SELECT n.name
             FROM tag_kind_names n
             JOIN tag_kinds k ON k.id = n.kind_id
             WHERE k.list_id = $1 AND n.locale = $2 AND k.id <> $3",
        ))
        .bind(list.0)
        .bind(&locale)
        .bind(kind.0)
        .fetch_all(&mut ***tx)
        .await?;
        if names
            .iter()
            .any(|existing| ribotag::normalize(&existing.name) == ribotag::normalize(&name))
        {
            return Err(EditError::NameTaken { name });
        }
        sqlx::query(crate::sq(
            "INSERT INTO tag_kind_names (kind_id, locale, name)
             VALUES ($1, $2, $3)
             ON CONFLICT (kind_id, locale) DO UPDATE SET name = excluded.name",
        ))
        .bind(kind.0)
        .bind(&locale)
        .bind(&name)
        .execute(&mut ***tx)
        .await?;
    }

    if let Some(cardinality) = cardinality {
        if cardinality == Cardinality::One {
            let files: i64 = sqlx::query_scalar(crate::sq(
                "SELECT COUNT(*) FROM (
                     SELECT mt.filename
                     FROM media_tags mt
                     JOIN list_tags t ON t.id = mt.tag_id
                     WHERE t.kind_id = $1
                     GROUP BY mt.filename
                     HAVING COUNT(*) > 1
                 ) several",
            ))
            .bind(kind.0)
            .fetch_one(&mut ***tx)
            .await?;
            if files > 0 {
                return Err(EditError::SeveralTagsOfKind {
                    files: u64::try_from(files).unwrap_or(0),
                });
            }
        }
        let sort = i32::try_from(row.sort).map_err(|_| {
            EditError::Database(anyhow!("kind sort {} does not fit in i32", row.sort))
        })?;
        edit_locked_list_in(tx, list, |session| {
            existing_kind(session, kind)?;
            session.apply(vec![Change::UpsertKind {
                key: row.key.clone(),
                sort,
                cardinality,
            }])?;
            Ok(())
        })
        .await?;
    }

    if let Some(hue) = hue {
        sqlx::query(crate::sq("UPDATE tag_kinds SET hue = $1 WHERE id = $2"))
            .bind(hue.as_str())
            .bind(kind.0)
            .execute(&mut ***tx)
            .await?;
    }
    Ok(())
}

/// Applies the requested name, cardinality and hue changes to a kind.
pub async fn update_kind(
    write: &mut crate::authorized::Authorized,
    list: ListId,
    kind: ribotag::KindId,
    patch: KindPatch,
    locale: &str,
) -> Result<(), EditError> {
    update_kind_in(write.tx(), list, kind, patch, locale).await
}
