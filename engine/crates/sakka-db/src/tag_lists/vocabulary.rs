use std::collections::HashMap;
use std::convert::Infallible;

use anyhow::{Result, anyhow};
use ribotag::{
    Alias, Cardinality, Group, GroupId, GroupName, Implication, Kind, KindId, Name, Origin,
    OtherName, Snapshot, Tag, TagId,
};

use crate::content_references::Connection;

use super::ListId;

#[derive(Debug, sqlx::FromRow)]
struct KindRow {
    id: i64,
    key: String,
    sort: i64,
    cardinality: String,
}

#[derive(Debug, sqlx::FromRow)]
struct GroupRow {
    id: i64,
    kind_id: i64,
    parent_id: Option<i64>,
    key: String,
    sort: i64,
}

#[derive(Debug, sqlx::FromRow)]
struct GroupNameRow {
    group_id: i64,
    locale: String,
    name: String,
}

#[derive(Debug, sqlx::FromRow)]
struct TagRow {
    id: i64,
    kind_id: i64,
    group_id: i64,
    group_origin: String,
    canonical: String,
}

#[derive(Debug, sqlx::FromRow)]
struct NameRow {
    tag_id: i64,
    locale: String,
    name: String,
    origin: String,
}

#[derive(Debug, sqlx::FromRow)]
struct OtherNameRow {
    tag_id: i64,
    locale: String,
    name: String,
    origin: String,
}

#[derive(Debug, sqlx::FromRow)]
struct AliasRow {
    scheme: String,
    key: String,
    tag_id: i64,
    origin: String,
}

#[derive(Debug, sqlx::FromRow)]
struct ImplicationRow {
    tag_id: i64,
    implies_tag_id: i64,
}

fn sort(value: i64, table: &str, row: i64) -> Result<i32> {
    i32::try_from(value).map_err(|_| anyhow!("{table} row {row} sort {value} does not fit in i32"))
}

fn cardinality(value: &str, row: i64) -> Result<Cardinality> {
    Cardinality::parse(value)
        .ok_or_else(|| anyhow!("tag_kinds row {row} cardinality {value:?} is invalid"))
}

fn origin(value: &str, table: &str, row: impl std::fmt::Display) -> Result<Origin> {
    Origin::parse(value).ok_or_else(|| anyhow!("{table} row {row} origin {value:?} is invalid"))
}

/// Reads one list's rows as a Ribotag [`Snapshot`]. A list with no rows, or no
/// such list, gives an empty snapshot. Outside a write transaction the eight
/// reads are separate statements, so callers that need one view must provide
/// the transaction themselves.
pub async fn load_snapshot(conn: &mut Connection, list: ListId) -> Result<Snapshot> {
    let kinds = sqlx::query_as::<_, KindRow>(crate::sq(
        "SELECT id, key, sort, cardinality
         FROM tag_kinds
         WHERE list_id = $1
         ORDER BY id",
    ))
    .bind(list.0)
    .fetch_all(&mut *conn)
    .await?;
    let kinds = kinds
        .into_iter()
        .map(|row| {
            Ok(Kind {
                id: KindId(row.id),
                key: row.key,
                sort: sort(row.sort, "tag_kinds", row.id)?,
                cardinality: cardinality(&row.cardinality, row.id)?,
            })
        })
        .collect::<Result<Vec<_>>>()?;

    let groups = sqlx::query_as::<_, GroupRow>(crate::sq(
        "SELECT id, kind_id, parent_id, key, sort
         FROM tag_groups
         WHERE list_id = $1
         ORDER BY id",
    ))
    .bind(list.0)
    .fetch_all(&mut *conn)
    .await?;
    let groups = groups
        .into_iter()
        .map(|row| {
            Ok(Group {
                id: GroupId(row.id),
                kind: KindId(row.kind_id),
                parent: row.parent_id.map(GroupId),
                key: row.key,
                sort: sort(row.sort, "tag_groups", row.id)?,
            })
        })
        .collect::<Result<Vec<_>>>()?;

    let group_names = sqlx::query_as::<_, GroupNameRow>(crate::sq(
        "SELECT n.group_id, n.locale, n.name
         FROM tag_group_names n
         JOIN tag_groups g ON g.id = n.group_id
         WHERE g.list_id = $1
         ORDER BY n.group_id, n.locale",
    ))
    .bind(list.0)
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|row| GroupName {
        group: GroupId(row.group_id),
        locale: row.locale,
        name: row.name,
    })
    .collect();

    let tags = sqlx::query_as::<_, TagRow>(crate::sq(
        "SELECT id, kind_id, group_id, group_origin, canonical
         FROM list_tags
         WHERE list_id = $1
         ORDER BY id",
    ))
    .bind(list.0)
    .fetch_all(&mut *conn)
    .await?;
    let tags = tags
        .into_iter()
        .map(|row| {
            Ok(Tag {
                id: TagId(row.id),
                kind: KindId(row.kind_id),
                group: GroupId(row.group_id),
                group_origin: origin(&row.group_origin, "list_tags", row.id)?,
                canonical: row.canonical,
            })
        })
        .collect::<Result<Vec<_>>>()?;

    let names = sqlx::query_as::<_, NameRow>(crate::sq(
        "SELECT n.tag_id, n.locale, n.name, n.origin
         FROM list_tag_names n
         JOIN list_tags t ON t.id = n.tag_id
         WHERE t.list_id = $1
         ORDER BY n.tag_id, n.locale",
    ))
    .bind(list.0)
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|row| {
        Ok(Name {
            tag: TagId(row.tag_id),
            locale: row.locale.clone(),
            name: row.name,
            origin: origin(
                &row.origin,
                "list_tag_names",
                format!("{} {:?}", row.tag_id, row.locale),
            )?,
        })
    })
    .collect::<Result<Vec<_>>>()?;

    let other_names = sqlx::query_as::<_, OtherNameRow>(crate::sq(
        "SELECT n.tag_id, n.locale, n.name, n.origin
         FROM list_tag_other_names n
         JOIN list_tags t ON t.id = n.tag_id
         WHERE t.list_id = $1
         ORDER BY n.tag_id, n.locale, n.name",
    ))
    .bind(list.0)
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|row| {
        Ok(OtherName {
            tag: TagId(row.tag_id),
            locale: row.locale.clone(),
            name: row.name.clone(),
            origin: origin(
                &row.origin,
                "list_tag_other_names",
                format!("{} {:?} {:?}", row.tag_id, row.locale, row.name),
            )?,
        })
    })
    .collect::<Result<Vec<_>>>()?;

    let aliases = sqlx::query_as::<_, AliasRow>(crate::sq(
        "SELECT scheme, key, tag_id, origin
         FROM list_tag_aliases
         WHERE list_id = $1
         ORDER BY scheme, key",
    ))
    .bind(list.0)
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|row| {
        Ok(Alias {
            scheme: row.scheme.clone(),
            key: row.key.clone(),
            tag: TagId(row.tag_id),
            origin: origin(
                &row.origin,
                "list_tag_aliases",
                format!("{:?} {:?}", row.scheme, row.key),
            )?,
        })
    })
    .collect::<Result<Vec<_>>>()?;

    let implications = sqlx::query_as::<_, ImplicationRow>(crate::sq(
        "SELECT i.tag_id, i.implies_tag_id
         FROM list_tag_implications i
         JOIN list_tags t ON t.id = i.tag_id
         WHERE t.list_id = $1
         ORDER BY i.tag_id, i.implies_tag_id",
    ))
    .bind(list.0)
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|row| Implication {
        tag: TagId(row.tag_id),
        implies: TagId(row.implies_tag_id),
    })
    .collect();

    Ok(Snapshot {
        kinds,
        groups,
        group_names,
        tags,
        names,
        other_names,
        aliases,
        implications,
    })
}

/// Maps ids a session gave new rows to the ids its database assigned. Ids that
/// existed before the edit map to themselves, as do ids the edit created and
/// removed again; those ids have no database row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IdMap {
    kinds: HashMap<i64, i64>,
    groups: HashMap<i64, i64>,
    tags: HashMap<i64, i64>,
}

impl IdMap {
    /// Returns the database id of the kind the edit's session named `memory`.
    /// An id that was not inserted by the edit maps to itself.
    pub fn kind(&self, memory: KindId) -> KindId {
        KindId(*self.kinds.get(&memory.0).unwrap_or(&memory.0))
    }

    /// Returns the database id of the group the edit's session named `memory`.
    /// An id that was not inserted by the edit maps to itself.
    pub fn group(&self, memory: GroupId) -> GroupId {
        GroupId(*self.groups.get(&memory.0).unwrap_or(&memory.0))
    }

    /// Returns the database id of the tag the edit's session named `memory`.
    /// An id that was not inserted by the edit maps to itself.
    pub fn tag(&self, memory: TagId) -> TagId {
        TagId(*self.tags.get(&memory.0).unwrap_or(&memory.0))
    }

    pub(crate) fn kind_inserted(&mut self, memory: KindId, database: KindId) {
        self.kinds.insert(memory.0, database.0);
    }

    pub(crate) fn group_inserted(&mut self, memory: GroupId, database: GroupId) {
        self.groups.insert(memory.0, database.0);
    }

    pub(crate) fn tag_inserted(&mut self, memory: TagId, database: TagId) {
        self.tags.insert(memory.0, database.0);
    }
}

/// Why an edit could not be loaded, applied, or written.
#[derive(Debug)]
pub enum EditError {
    /// Ribotag refused a change or its in-memory session could not open. The
    /// refusals an editor can cause have their own variants, so this means a
    /// bug or damaged rows, and its text names internal ids.
    Session(ribotag::Error<Infallible>),
    /// The loaded or edited rows do not form a valid Ribotag vocabulary. Like
    /// `Session`, this means a bug or damaged rows.
    Vocabulary(ribotag::VocabularyError),
    /// The requested list row was not found.
    UnknownList(ListId),
    /// The session's store lost a kind or a group. Ribotag has no change that
    /// removes either, so this means a bug.
    Removed { what: &'static str, id: i64 },
    /// A tag or kind name is already used in its kind or list.
    NameTaken { name: String },
    /// A tag is being merged into itself.
    SameTag { id: i64 },
    /// An id from the caller does not belong to the edited list.
    NotInList { what: &'static str, id: i64 },
    /// The built-in Rating list does not permit this structural edit.
    Builtin,
    /// The space that owns a list always uses it.
    OwnerSpace,
    /// The list is not offered to this space.
    NotOffered,
    /// Only an instance list can be offered to all spaces.
    InstanceListOnly,
    /// The file's space does not use this list.
    ListNotUsed { list: i64 },
    /// No such media file exists.
    UnknownMedia,
    /// A file can carry only one tag of this kind.
    OneTagPerKind { kind: i64 },
    /// Another space uses this list.
    UsedByOtherSpaces { spaces: u64 },
    /// Files carry two or more tags of a kind that would allow only one.
    SeveralTagsOfKind { files: u64 },
    /// The two tags of a merge, by their shown names, are of different kinds.
    MergeAcrossKinds { from: String, into: String },
    /// A tag, by its shown name, was asked to imply itself.
    ImpliesItself { tag: String },
    /// `tag` cannot imply `implies`, because `implies` already implies `tag`,
    /// directly or through other tags. Both are shown names.
    ImplicationCycle { tag: String, implies: String },
    /// One of the two tags of a merge implies a third tag that implies the
    /// other, so the merged tag would imply itself. Both are shown names.
    MergeCycle { from: String, into: String },
    /// Text failed the tag-list name rules.
    InvalidText { field: &'static str },
    /// A database write or read failed.
    Database(anyhow::Error),
}

impl std::fmt::Display for EditError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Session(error) => write!(formatter, "{error}"),
            Self::Vocabulary(error) => write!(formatter, "{error}"),
            Self::UnknownList(ListId(id)) => {
                write!(formatter, "tag list {id} does not exist")
            }
            Self::Removed { what, id } => write!(
                formatter,
                "the edit removed {what} {id}; tag lists never remove kinds or groups"
            ),
            Self::NameTaken { name } => {
                write!(formatter, "the name {name} is already taken")
            }
            Self::SameTag { .. } => write!(formatter, "a tag cannot be merged into itself"),
            Self::NotInList { what, id } => write!(formatter, "{what} {id} is not in this list"),
            Self::Builtin => write!(formatter, "the Rating list does not allow this change"),
            Self::OwnerSpace => write!(formatter, "the space that owns a list always uses it"),
            Self::NotOffered => write!(formatter, "the list is not offered to this space"),
            Self::InstanceListOnly => {
                write!(
                    formatter,
                    "only an instance list can be offered to all spaces"
                )
            }
            Self::ListNotUsed { list } => {
                write!(formatter, "the file's space does not use list {list}")
            }
            Self::UnknownMedia => write!(formatter, "no such media file"),
            Self::OneTagPerKind { kind } => {
                write!(formatter, "a file can carry only one tag of kind {kind}")
            }
            Self::UsedByOtherSpaces { spaces } => {
                write!(formatter, "{spaces} other spaces use this list")
            }
            Self::SeveralTagsOfKind { files: 1 } => {
                write!(formatter, "1 file carries two or more tags of this kind")
            }
            Self::SeveralTagsOfKind { files } => {
                write!(
                    formatter,
                    "{files} files carry two or more tags of this kind"
                )
            }
            Self::MergeAcrossKinds { from, into } => {
                write!(
                    formatter,
                    "\"{from}\" and \"{into}\" are of different kinds"
                )
            }
            Self::ImpliesItself { tag } => write!(formatter, "\"{tag}\" cannot imply itself"),
            Self::ImplicationCycle { tag, implies } => write!(
                formatter,
                "\"{tag}\" cannot imply \"{implies}\", because \"{implies}\" already implies \"{tag}\""
            ),
            Self::MergeCycle { from, into } => write!(
                formatter,
                "merging \"{from}\" into \"{into}\" would make \"{into}\" imply itself"
            ),
            Self::InvalidText { field } => write!(
                formatter,
                "{field} is empty, longer than 200 characters or contains a control character"
            ),
            Self::Database(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for EditError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Session(error) => Some(error),
            Self::Vocabulary(error) => Some(error),
            Self::UnknownList(_) => None,
            Self::Removed { .. } => None,
            Self::NameTaken { .. } => None,
            Self::SameTag { .. } => None,
            Self::NotInList { .. } => None,
            Self::Builtin => None,
            Self::OwnerSpace => None,
            Self::NotOffered => None,
            Self::InstanceListOnly => None,
            Self::ListNotUsed { .. } => None,
            Self::UnknownMedia => None,
            Self::OneTagPerKind { .. } => None,
            Self::UsedByOtherSpaces { .. } => None,
            Self::SeveralTagsOfKind { .. } => None,
            Self::MergeAcrossKinds { .. } => None,
            Self::ImpliesItself { .. } => None,
            Self::ImplicationCycle { .. } => None,
            Self::MergeCycle { .. } => None,
            Self::InvalidText { .. } => None,
            Self::Database(error) => Some(error.as_ref()),
        }
    }
}

impl From<ribotag::Error<Infallible>> for EditError {
    fn from(error: ribotag::Error<Infallible>) -> Self {
        Self::Session(error)
    }
}

impl From<ribotag::VocabularyError> for EditError {
    fn from(error: ribotag::VocabularyError) -> Self {
        Self::Vocabulary(error)
    }
}

impl From<anyhow::Error> for EditError {
    fn from(error: anyhow::Error) -> Self {
        Self::Database(error)
    }
}

impl From<sqlx::Error> for EditError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error.into())
    }
}

/// Locks a list for the caller's write transaction and advances its revision.
pub(super) async fn lock_list(
    tx: &mut crate::WriteTransaction,
    list: ListId,
) -> Result<(), EditError> {
    let updated = sqlx::query(crate::sq(
        "UPDATE tag_lists SET revision = revision + 1, updated_at = $2 WHERE id = $1",
    ))
    .bind(list.0)
    .bind(sakka_content::dates::now_seconds())
    .execute(&mut ***tx)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(EditError::UnknownList(list));
    }
    Ok(())
}

/// Runs an edit after the caller has locked the list in this transaction.
pub(super) async fn edit_locked_list_in<T>(
    tx: &mut crate::WriteTransaction,
    list: ListId,
    edit: impl FnOnce(&mut ribotag::Session<ribotag::MemoryStore>) -> Result<T, EditError>,
) -> Result<(T, IdMap), EditError> {
    let before = load_snapshot(tx, list).await?;
    let mut session = ribotag::Session::open(ribotag::MemoryStore::from_snapshot(before.clone()))?;
    let value = edit(&mut session)?;
    let after = session.store().snapshot().clone();
    let ids = super::diff::write_in(tx, list, &before, &after).await?;
    Ok((value, ids))
}

/// Runs an edit inside the caller's write transaction.
///
/// It updates the list revision first, locking the row so PostgreSQL edits run
/// one after another as SQLite edits do. On an error the caller must roll back
/// by dropping the transaction; rows written before the error otherwise remain
/// in it. The session gives new rows ids above the list's highest id. Such an
/// id can equal a tag deleted earlier or a tag of another list, so the caller
/// must check every id from outside the edit against the list before creating
/// anything. `MergeTag` deletes the merged tag row and its `media_tags` rows
/// through the cascade; move those links first when keeping them.
pub async fn edit_list_in<T>(
    tx: &mut crate::WriteTransaction,
    list: ListId,
    edit: impl FnOnce(&mut ribotag::Session<ribotag::MemoryStore>) -> Result<T, EditError>,
) -> Result<(T, IdMap), EditError> {
    lock_list(tx, list).await?;
    edit_locked_list_in(tx, list, edit).await
}
