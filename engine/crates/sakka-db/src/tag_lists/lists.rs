//! Ownership, offers and attachments for tag lists.
//!
//! An instance-owned list applies to root media and can be offered to every
//! space. A space-owned list is always available to its owner and can be
//! offered to other spaces one at a time.

use std::collections::HashSet;

use ribotag::Cardinality;

use crate::content_references::Connection;

use super::rules::{check_locale, check_text, refuse_builtin};
use super::vocabulary::lock_list;
use super::{EditError, ListId};

/// Who owns a tag list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Owner {
    /// The Sakka instance owns the list.
    Instance,
    /// A space owns the list.
    Space(String),
}

/// A tag list a space may use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListRef {
    /// The database id of the list.
    pub id: ListId,
    /// The list's display name.
    pub name: String,
    /// The list's icon name.
    pub icon: String,
    /// The list's owner.
    pub owner: Owner,
    /// The built-in identifier, if this is a built-in list.
    pub builtin: Option<String>,
    /// Whether an instance list is offered to every space.
    pub offered_to_all: bool,
}

/// Whether a delete or merge may go ahead while other spaces use the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OtherSpaces {
    /// Go ahead (instance admins).
    Allow,
    /// Refuse while another space uses the list (space admins).
    Refuse,
}

/// Icons available for tag lists.
pub const LIST_ICONS: [&str; 24] = [
    "tag-group",
    "catalog",
    "star",
    "user",
    "events",
    "location",
    "earth",
    "building",
    "tree",
    "wheat",
    "sun",
    "calendar",
    "camera",
    "image",
    "color-palette",
    "paint-brush",
    "pen",
    "book",
    "music",
    "game-console",
    "face-satisfied",
    "favorite",
    "bookmark",
    "flag",
];

#[derive(Debug, sqlx::FromRow)]
struct ListRow {
    owner_space: Option<String>,
    builtin: Option<String>,
    offered_to_all: bool,
}

#[derive(Debug, sqlx::FromRow)]
pub(crate) struct ListRefRow {
    id: i64,
    name: String,
    icon: String,
    owner_space: Option<String>,
    builtin: Option<String>,
    offered_to_all: bool,
}

pub(crate) fn list_ref(row: ListRefRow) -> ListRef {
    ListRef {
        id: ListId(row.id),
        name: row.name,
        icon: row.icon,
        owner: row.owner_space.map_or(Owner::Instance, Owner::Space),
        builtin: row.builtin,
        offered_to_all: row.offered_to_all,
    }
}

/// Locks one list row without advancing its revision.
async fn lock_list_row(
    tx: &mut crate::WriteTransaction,
    list: ListId,
) -> Result<ListRow, EditError> {
    #[cfg(feature = "postgres")]
    let sql = "SELECT owner_space, builtin, offered_to_all
               FROM tag_lists WHERE id = $1 FOR UPDATE";
    #[cfg(feature = "sqlite")]
    let sql = "SELECT owner_space, builtin, offered_to_all
               FROM tag_lists WHERE id = $1";
    sqlx::query_as::<_, ListRow>(crate::sq(sql))
        .bind(list.0)
        .fetch_optional(&mut ***tx)
        .await?
        .ok_or(EditError::UnknownList(list))
}

/// The body of [`create_list`], on a transaction the caller opened.
pub(crate) async fn create_list_in(
    tx: &mut crate::WriteTransaction,
    owner: &Owner,
    name: &str,
    locale: &str,
) -> Result<ListId, EditError> {
    let locale = check_locale(locale)?;
    let name = check_text("list name", name)?;
    let owner_space = match owner {
        Owner::Instance => None,
        Owner::Space(space) => Some(space.as_str()),
    };
    let now = sakka_content::dates::now_seconds();
    let id: i64 = sqlx::query_scalar(crate::sq(
        "INSERT INTO tag_lists (name, owner_space, created_at, updated_at)
         VALUES ($1, $2, $3, $3)
         RETURNING id",
    ))
    .bind(&name)
    .bind(owner_space)
    .bind(now)
    .fetch_one(&mut ***tx)
    .await?;
    let list = ListId(id);
    super::kinds::create_kind_in(tx, list, "General", Cardinality::Many, &locale).await?;
    Ok(list)
}

/// Creates an empty list with its General kind.
pub async fn create_list(
    write: &mut crate::authorized::Authorized,
    owner: &Owner,
    name: &str,
    locale: &str,
) -> Result<ListId, EditError> {
    create_list_in(write.tx(), owner, name, locale).await
}

/// The body of [`rename_list`], on a transaction the caller opened.
pub(crate) async fn rename_list_in(
    tx: &mut crate::WriteTransaction,
    list: ListId,
    name: &str,
) -> Result<(), EditError> {
    let name = check_text("list name", name)?;
    lock_list(tx, list).await?;
    refuse_builtin(tx, list).await?;
    sqlx::query(crate::sq(
        "UPDATE tag_lists SET name = $2, updated_at = $3 WHERE id = $1",
    ))
    .bind(list.0)
    .bind(name)
    .bind(sakka_content::dates::now_seconds())
    .execute(&mut ***tx)
    .await?;
    Ok(())
}

/// Renames a list.
pub async fn rename_list(
    write: &mut crate::authorized::Authorized,
    list: ListId,
    name: &str,
) -> Result<(), EditError> {
    rename_list_in(write.tx(), list, name).await
}

/// The body of [`set_icon`], on a transaction the caller opened.
pub(crate) async fn set_icon_in(
    tx: &mut crate::WriteTransaction,
    list: ListId,
    icon: &str,
) -> Result<(), EditError> {
    if !LIST_ICONS.contains(&icon) {
        return Err(EditError::InvalidText { field: "icon" });
    }
    lock_list(tx, list).await?;
    refuse_builtin(tx, list).await?;
    sqlx::query(crate::sq(
        "UPDATE tag_lists SET icon = $2, updated_at = $3 WHERE id = $1",
    ))
    .bind(list.0)
    .bind(icon)
    .bind(sakka_content::dates::now_seconds())
    .execute(&mut ***tx)
    .await?;
    Ok(())
}

/// Changes a list's icon.
pub async fn set_icon(
    write: &mut crate::authorized::Authorized,
    list: ListId,
    icon: &str,
) -> Result<(), EditError> {
    set_icon_in(write.tx(), list, icon).await
}

/// The body of [`delete_list`], on a transaction the caller opened.
pub(crate) async fn delete_list_in(
    tx: &mut crate::WriteTransaction,
    list: ListId,
    other_spaces: OtherSpaces,
) -> Result<(), EditError> {
    lock_list(tx, list).await?;
    refuse_builtin(tx, list).await?;
    if other_spaces == OtherSpaces::Refuse {
        let spaces = other_spaces_using(tx, list).await?;
        if spaces > 0 {
            return Err(EditError::UsedByOtherSpaces { spaces });
        }
    }
    sqlx::query(crate::sq("DELETE FROM tag_lists WHERE id = $1"))
        .bind(list.0)
        .execute(&mut ***tx)
        .await?;
    Ok(())
}

/// Deletes a non-built-in list and all rows belonging to it.
pub async fn delete_list(
    write: &mut crate::authorized::Authorized,
    list: ListId,
    other_spaces: OtherSpaces,
) -> Result<(), EditError> {
    delete_list_in(write.tx(), list, other_spaces).await
}

/// The body of [`offer`], on a transaction the caller opened. It locks the
/// space before the list, as adding a list to a space and tagging a file do.
pub(crate) async fn offer_in(
    tx: &mut crate::WriteTransaction,
    list: ListId,
    space: &str,
) -> Result<(), EditError> {
    crate::grant_authority::lock_space(tx, space).await?;
    let row = lock_list_row(tx, list).await?;
    if row.builtin.is_some() {
        return Err(EditError::Builtin);
    }
    if row.owner_space.as_deref() == Some(space) {
        return Err(EditError::OwnerSpace);
    }
    sqlx::query(crate::sq(
        "INSERT INTO tag_list_offers (list_id, space) VALUES ($1, $2)
         ON CONFLICT (list_id, space) DO NOTHING",
    ))
    .bind(list.0)
    .bind(space)
    .execute(&mut ***tx)
    .await?;
    Ok(())
}

/// Offers a list to one space.
pub async fn offer(
    write: &mut crate::authorized::Authorized,
    list: ListId,
    space: &str,
) -> Result<(), EditError> {
    offer_in(write.tx(), list, space).await
}

/// The body of [`withdraw`], on a transaction the caller opened.
pub(crate) async fn withdraw_in(
    tx: &mut crate::WriteTransaction,
    list: ListId,
    space: &str,
) -> Result<(), EditError> {
    let row = lock_list_row(tx, list).await?;
    if row.builtin.is_some() {
        return Err(EditError::Builtin);
    }
    if row.owner_space.as_deref() == Some(space) {
        return Err(EditError::OwnerSpace);
    }
    sqlx::query(crate::sq(
        "DELETE FROM tag_list_offers WHERE list_id = $1 AND space = $2",
    ))
    .bind(list.0)
    .bind(space)
    .execute(&mut ***tx)
    .await?;
    if !row.offered_to_all {
        sqlx::query(crate::sq(
            "DELETE FROM tag_list_attachments WHERE list_id = $1 AND space = $2",
        ))
        .bind(list.0)
        .bind(space)
        .execute(&mut ***tx)
        .await?;
    }
    Ok(())
}

/// Withdraws a list from one space.
pub async fn withdraw(
    write: &mut crate::authorized::Authorized,
    list: ListId,
    space: &str,
) -> Result<(), EditError> {
    withdraw_in(write.tx(), list, space).await
}

/// The body of [`set_offered_to_all`], on a transaction the caller opened.
pub(crate) async fn set_offered_to_all_in(
    tx: &mut crate::WriteTransaction,
    list: ListId,
    on: bool,
) -> Result<(), EditError> {
    let row = lock_list_row(tx, list).await?;
    if row.builtin.is_some() {
        return Err(EditError::Builtin);
    }
    if row.owner_space.is_some() {
        return Err(EditError::InstanceListOnly);
    }
    sqlx::query(crate::sq(
        "UPDATE tag_lists SET offered_to_all = $2, updated_at = $3 WHERE id = $1",
    ))
    .bind(list.0)
    .bind(on)
    .bind(sakka_content::dates::now_seconds())
    .execute(&mut ***tx)
    .await?;
    if !on {
        sqlx::query(crate::sq(
            "DELETE FROM tag_list_attachments
             WHERE list_id = $1
               AND NOT EXISTS (
                   SELECT 1 FROM tag_list_offers AS o
                   WHERE o.list_id = tag_list_attachments.list_id
                     AND o.space = tag_list_attachments.space
               )",
        ))
        .bind(list.0)
        .execute(&mut ***tx)
        .await?;
    }
    Ok(())
}

/// Makes an instance-owned list available to every space, or turns that mode off.
pub async fn set_offered_to_all(
    write: &mut crate::authorized::Authorized,
    list: ListId,
    on: bool,
) -> Result<(), EditError> {
    set_offered_to_all_in(write.tx(), list, on).await
}

/// The body of [`add_to_space`], on a transaction the caller opened.
pub(crate) async fn add_to_space_in(
    tx: &mut crate::WriteTransaction,
    list: ListId,
    space: &str,
    user: Option<i64>,
) -> Result<(), EditError> {
    let row = lock_list_row(tx, list).await?;
    if row.builtin.is_some() {
        return Err(EditError::Builtin);
    }
    if row.owner_space.as_deref() == Some(space) {
        return Err(EditError::OwnerSpace);
    }
    let offered = if row.owner_space.is_none() && row.offered_to_all {
        true
    } else {
        sqlx::query_scalar::<_, bool>(crate::sq(
            "SELECT EXISTS (
                 SELECT 1 FROM tag_list_offers WHERE list_id = $1 AND space = $2
             )",
        ))
        .bind(list.0)
        .bind(space)
        .fetch_one(&mut ***tx)
        .await?
    };
    if !offered {
        return Err(EditError::NotOffered);
    }
    sqlx::query(crate::sq(
        "INSERT INTO tag_list_attachments (list_id, space, added_at, added_by)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (list_id, space) DO NOTHING",
    ))
    .bind(list.0)
    .bind(space)
    .bind(sakka_content::dates::now_seconds())
    .bind(user)
    .execute(&mut ***tx)
    .await?;
    Ok(())
}

/// Adds a list to a space's usable lists.
pub async fn add_to_space(
    write: &mut crate::authorized::Authorized,
    list: ListId,
    space: &str,
    user: Option<i64>,
) -> Result<(), EditError> {
    add_to_space_in(write.tx(), list, space, user).await
}

/// The body of [`remove_from_space`], on a transaction the caller opened.
pub(crate) async fn remove_from_space_in(
    tx: &mut crate::WriteTransaction,
    list: ListId,
    space: &str,
) -> Result<(), EditError> {
    let row = lock_list_row(tx, list).await?;
    if row.builtin.is_some() {
        return Err(EditError::Builtin);
    }
    if row.owner_space.as_deref() == Some(space) {
        return Err(EditError::OwnerSpace);
    }
    sqlx::query(crate::sq(
        "DELETE FROM tag_list_attachments WHERE list_id = $1 AND space = $2",
    ))
    .bind(list.0)
    .bind(space)
    .execute(&mut ***tx)
    .await?;
    Ok(())
}

/// Removes a list from a space's usable lists without removing its media tags.
pub async fn remove_from_space(
    write: &mut crate::authorized::Authorized,
    list: ListId,
    space: &str,
) -> Result<(), EditError> {
    remove_from_space_in(write.tx(), list, space).await
}

/// Counts places other than the owner that have used a list.
pub async fn other_spaces_using(conn: &mut Connection, list: ListId) -> Result<u64, sqlx::Error> {
    let owner: Option<Option<String>> =
        sqlx::query_scalar(crate::sq("SELECT owner_space FROM tag_lists WHERE id = $1"))
            .bind(list.0)
            .fetch_optional(&mut *conn)
            .await?;
    let Some(owner) = owner else {
        return Ok(0);
    };
    let mut places = HashSet::new();
    let attachments: Vec<String> = sqlx::query_scalar(crate::sq(
        "SELECT space FROM tag_list_attachments WHERE list_id = $1",
    ))
    .bind(list.0)
    .fetch_all(&mut *conn)
    .await?;
    places.extend(attachments.into_iter().map(Some));
    let spaces: Vec<Option<String>> = sqlx::query_scalar(crate::sq(
        "SELECT DISTINCT space FROM media_tags WHERE list_id = $1",
    ))
    .bind(list.0)
    .fetch_all(&mut *conn)
    .await?;
    places.extend(spaces);
    Ok(places.into_iter().filter(|place| *place != owner).count() as u64)
}

/// Lists usable for media in `space`; `None` denotes root media.
pub async fn lists_for_space(
    conn: &mut Connection,
    space: Option<&str>,
) -> Result<Vec<ListRef>, sqlx::Error> {
    let rows = if let Some(space) = space {
        sqlx::query_as::<_, ListRefRow>(crate::sq(
            "SELECT l.id, l.name, l.icon, l.owner_space, l.builtin, l.offered_to_all
             FROM tag_lists l
             WHERE l.builtin = $2
                OR l.owner_space = $1
                OR EXISTS (
                    SELECT 1 FROM tag_list_attachments a
                    WHERE a.list_id = l.id AND a.space = $1
                )
             ORDER BY CASE WHEN l.builtin IS NULL THEN 1 ELSE 0 END,
                      l.name, l.id",
        ))
        .bind(space)
        .bind(super::rating::RATING)
        .fetch_all(&mut *conn)
        .await?
    } else {
        sqlx::query_as::<_, ListRefRow>(crate::sq(
            "SELECT l.id, l.name, l.icon, l.owner_space, l.builtin, l.offered_to_all
             FROM tag_lists l
             WHERE l.owner_space IS NULL
             ORDER BY CASE WHEN l.builtin IS NULL THEN 1 ELSE 0 END,
                      l.name, l.id",
        ))
        .fetch_all(&mut *conn)
        .await?
    };
    Ok(rows.into_iter().map(list_ref).collect())
}

/// Releases lists owned by a space before that space is deleted: a list
/// another space uses (see [`other_spaces_using`]) passes to the instance, so
/// no other space's files lose tags; the rest are deleted. Locks the space's
/// lists first, so an `add_to_space` committing meanwhile is counted.
pub async fn release_space_lists_in(conn: &mut Connection, space: &str) -> Result<(), sqlx::Error> {
    #[cfg(feature = "postgres")]
    let lock_sql = "SELECT id FROM tag_lists WHERE owner_space = $1 ORDER BY id FOR UPDATE";
    #[cfg(feature = "sqlite")]
    let lock_sql = "SELECT id FROM tag_lists WHERE owner_space = $1 ORDER BY id";
    let lists: Vec<i64> = sqlx::query_scalar(crate::sq(lock_sql))
        .bind(space)
        .fetch_all(&mut *conn)
        .await?;
    let now = sakka_content::dates::now_seconds();
    for list in lists {
        if other_spaces_using(conn, ListId(list)).await? > 0 {
            sqlx::query(crate::sq(
                "UPDATE tag_lists SET owner_space = NULL, updated_at = $2 WHERE id = $1",
            ))
            .bind(list)
            .bind(now)
            .execute(&mut *conn)
            .await?;
        } else {
            sqlx::query(crate::sq("DELETE FROM tag_lists WHERE id = $1"))
                .bind(list)
                .execute(&mut *conn)
                .await?;
        }
    }
    Ok(())
}
