//! Creation and editing of tag-list tags and their relationships.
//!
//! Every function locks the list first; on any error the caller drops the transaction.

use anyhow::anyhow;
use ribotag::{AssignedId, Change, Origin};

use super::lists::OtherSpaces;
use super::rules::{
    check_locale, check_text, existing_kind, existing_tag, read_shown_name, refuse_builtin,
    shown_name, tag_name_taken,
};
use super::vocabulary::{edit_locked_list_in, lock_list};
use super::{EditError, ListId};

/// The body of [`create_tag`], on a transaction the caller opened.
pub(crate) async fn create_tag_in(
    tx: &mut crate::WriteTransaction,
    list: ListId,
    kind: ribotag::KindId,
    name: &str,
    locale: &str,
) -> Result<ribotag::TagId, EditError> {
    let locale = check_locale(locale)?;
    let name = check_text("tag name", name)?;
    lock_list(tx, list).await?;
    refuse_builtin(tx, list).await?;
    let (memory_tag, ids) = edit_locked_list_in(tx, list, |session| {
        existing_kind(session, kind)?;
        if tag_name_taken(session, kind, &name, None) {
            return Err(EditError::NameTaken { name: name.clone() });
        }
        let group = session.vocabulary().unsorted_group(kind)?;
        let applied = session.apply(vec![Change::CreateTag {
            kind,
            group,
            canonical: ribotag::normalize(&name),
            origin: Origin::Curated,
        }])?;
        let tag = match applied.assigned.first().copied().flatten() {
            Some(AssignedId::Tag(tag)) => tag,
            found => {
                return Err(EditError::Database(anyhow!(
                    "Ribotag assigned {found:?} for a new tag"
                )));
            }
        };
        session.apply(vec![Change::SetName {
            tag,
            locale: locale.clone(),
            name: name.clone(),
            origin: Origin::Curated,
        }])?;
        Ok(tag)
    })
    .await?;
    Ok(ids.tag(memory_tag))
}

/// Creates a curated tag with a localized display name.
pub async fn create_tag(
    write: &mut crate::authorized::Authorized,
    list: ListId,
    kind: ribotag::KindId,
    name: &str,
    locale: &str,
) -> Result<ribotag::TagId, EditError> {
    create_tag_in(write.tx(), list, kind, name, locale).await
}

/// The body of [`rename_tag`], on a transaction the caller opened.
pub(crate) async fn rename_tag_in(
    tx: &mut crate::WriteTransaction,
    list: ListId,
    tag: ribotag::TagId,
    name: &str,
    locale: &str,
) -> Result<(), EditError> {
    let locale = check_locale(locale)?;
    let name = check_text("tag name", name)?;
    lock_list(tx, list).await?;
    edit_locked_list_in(tx, list, |session| {
        rename_step(session, tag, &name, &locale)
    })
    .await?;
    Ok(())
}

/// Replaces a tag's display name without changing its canonical name.
pub async fn rename_tag(
    write: &mut crate::authorized::Authorized,
    list: ListId,
    tag: ribotag::TagId,
    name: &str,
    locale: &str,
) -> Result<(), EditError> {
    rename_tag_in(write.tx(), list, tag, name, locale).await
}

/// The body of [`add_alias`], on a transaction the caller opened.
pub(crate) async fn add_alias_in(
    tx: &mut crate::WriteTransaction,
    list: ListId,
    tag: ribotag::TagId,
    alias: &str,
    locale: &str,
) -> Result<(), EditError> {
    let locale = check_locale(locale)?;
    let alias = check_text("alias", alias)?;
    lock_list(tx, list).await?;
    edit_locked_list_in(tx, list, |session| {
        add_alias_step(session, tag, &alias, &locale)
    })
    .await?;
    Ok(())
}

/// Adds a curated alias (other name) to a tag.
pub async fn add_alias(
    write: &mut crate::authorized::Authorized,
    list: ListId,
    tag: ribotag::TagId,
    alias: &str,
    locale: &str,
) -> Result<(), EditError> {
    add_alias_in(write.tx(), list, tag, alias, locale).await
}

/// The body of [`remove_alias`], on a transaction the caller opened.
pub(crate) async fn remove_alias_in(
    tx: &mut crate::WriteTransaction,
    list: ListId,
    tag: ribotag::TagId,
    alias: &str,
    locale: &str,
) -> Result<(), EditError> {
    let locale = check_locale(locale)?;
    let alias = alias.trim().to_owned();
    lock_list(tx, list).await?;
    edit_locked_list_in(tx, list, |session| {
        remove_alias_step(session, tag, &alias, &locale)
    })
    .await?;
    Ok(())
}

/// Removes an exact alias when the tag holds one.
pub async fn remove_alias(
    write: &mut crate::authorized::Authorized,
    list: ListId,
    tag: ribotag::TagId,
    alias: &str,
    locale: &str,
) -> Result<(), EditError> {
    remove_alias_in(write.tx(), list, tag, alias, locale).await
}

/// The body of [`add_implication`], on a transaction the caller opened.
pub(crate) async fn add_implication_in(
    tx: &mut crate::WriteTransaction,
    list: ListId,
    tag: ribotag::TagId,
    implies: ribotag::TagId,
    locale: &str,
) -> Result<(), EditError> {
    let locale = check_locale(locale)?;
    lock_list(tx, list).await?;
    refuse_builtin(tx, list).await?;
    edit_locked_list_in(tx, list, |session| {
        add_implication_step(session, tag, implies, &locale)
    })
    .await?;
    Ok(())
}

/// Adds an implication edge between two tags. A refusal names the tags by
/// their names in `locale`.
pub async fn add_implication(
    write: &mut crate::authorized::Authorized,
    list: ListId,
    tag: ribotag::TagId,
    implies: ribotag::TagId,
    locale: &str,
) -> Result<(), EditError> {
    add_implication_in(write.tx(), list, tag, implies, locale).await
}

/// The body of [`remove_implication`], on a transaction the caller opened.
pub(crate) async fn remove_implication_in(
    tx: &mut crate::WriteTransaction,
    list: ListId,
    tag: ribotag::TagId,
    implies: ribotag::TagId,
) -> Result<(), EditError> {
    lock_list(tx, list).await?;
    refuse_builtin(tx, list).await?;
    edit_locked_list_in(tx, list, |session| {
        remove_implication_step(session, tag, implies)
    })
    .await?;
    Ok(())
}

/// Removes an implication edge when the vocabulary has that implication.
pub async fn remove_implication(
    write: &mut crate::authorized::Authorized,
    list: ListId,
    tag: ribotag::TagId,
    implies: ribotag::TagId,
) -> Result<(), EditError> {
    remove_implication_in(write.tx(), list, tag, implies).await
}

/// The changes [`update_tag`] makes to one tag, in the order it makes them.
#[derive(Debug, Default)]
pub struct TagUpdate<'a> {
    /// Aliases to remove, each matched exactly after trimming.
    pub remove_aliases: &'a [String],
    /// Tags to stop implying.
    pub remove_implications: &'a [ribotag::TagId],
    /// The new display name.
    pub name: Option<&'a str>,
    /// Aliases to add.
    pub add_aliases: &'a [String],
    /// Tags to imply; each must belong to the list.
    pub add_implications: &'a [ribotag::TagId],
}

/// The body of [`update_tag`], on a transaction the caller opened.
pub(crate) async fn update_tag_in(
    tx: &mut crate::WriteTransaction,
    list: ListId,
    tag: ribotag::TagId,
    update: &TagUpdate<'_>,
    locale: &str,
) -> Result<(), EditError> {
    let locale = check_locale(locale)?;
    let name = update
        .name
        .map(|name| check_text("tag name", name))
        .transpose()?;
    let add_aliases = update
        .add_aliases
        .iter()
        .map(|alias| check_text("alias", alias))
        .collect::<Result<Vec<_>, _>>()?;
    lock_list(tx, list).await?;
    if !update.remove_implications.is_empty() || !update.add_implications.is_empty() {
        refuse_builtin(tx, list).await?;
    }
    edit_locked_list_in(tx, list, |session| {
        existing_tag(session, tag)?;
        for alias in update.remove_aliases {
            remove_alias_step(session, tag, alias.trim(), &locale)?;
        }
        for &implies in update.remove_implications {
            remove_implication_step(session, tag, implies)?;
        }
        if let Some(name) = &name {
            rename_step(session, tag, name, &locale)?;
        }
        for alias in &add_aliases {
            add_alias_step(session, tag, alias, &locale)?;
        }
        for &implies in update.add_implications {
            add_implication_step(session, tag, implies, &locale)?;
        }
        Ok(())
    })
    .await?;
    Ok(())
}

/// Removes aliases and implications, renames the tag, then adds aliases and
/// implications, loading and writing the list once. Removing first lets one
/// update swap an alias for another spelling of it. Implication changes are
/// refused on the built-in Rating list.
pub async fn update_tag(
    write: &mut crate::authorized::Authorized,
    list: ListId,
    tag: ribotag::TagId,
    update: &TagUpdate<'_>,
    locale: &str,
) -> Result<(), EditError> {
    update_tag_in(write.tx(), list, tag, update, locale).await
}

fn rename_step(
    session: &mut ribotag::Session<ribotag::MemoryStore>,
    tag: ribotag::TagId,
    name: &str,
    locale: &str,
) -> Result<(), EditError> {
    let row = existing_tag(session, tag)?;
    if tag_name_taken(session, row.kind, name, Some(tag)) {
        return Err(EditError::NameTaken {
            name: name.to_owned(),
        });
    }
    session.apply(vec![Change::SetName {
        tag,
        locale: locale.to_owned(),
        name: name.to_owned(),
        origin: Origin::Curated,
    }])?;
    Ok(())
}

/// Adds the alias unless the tag already holds a name that normalizes the
/// same.
fn add_alias_step(
    session: &mut ribotag::Session<ribotag::MemoryStore>,
    tag: ribotag::TagId,
    alias: &str,
    locale: &str,
) -> Result<(), EditError> {
    let row = existing_tag(session, tag)?;
    if tag_name_taken(session, row.kind, alias, Some(tag)) {
        return Err(EditError::NameTaken {
            name: alias.to_owned(),
        });
    }
    let normalized = ribotag::normalize(alias);
    if session
        .vocabulary()
        .tags_named(row.kind, &normalized)
        .contains(&tag)
    {
        return Ok(());
    }
    session.apply(vec![Change::AddOtherName {
        tag,
        locale: locale.to_owned(),
        name: alias.to_owned(),
        origin: Origin::Curated,
    }])?;
    Ok(())
}

/// Removes the alias when the tag holds exactly that alias in `locale`.
fn remove_alias_step(
    session: &mut ribotag::Session<ribotag::MemoryStore>,
    tag: ribotag::TagId,
    alias: &str,
    locale: &str,
) -> Result<(), EditError> {
    existing_tag(session, tag)?;
    if !session
        .store()
        .snapshot()
        .other_names
        .iter()
        .any(|row| row.tag == tag && row.locale == locale && row.name == alias)
    {
        return Ok(());
    }
    session.apply(vec![Change::RemoveOtherName {
        tag,
        locale: locale.to_owned(),
        name: alias.to_owned(),
    }])?;
    Ok(())
}

/// Adds the implication. A refusal for a cycle names the tags by their names
/// in `locale`.
fn add_implication_step(
    session: &mut ribotag::Session<ribotag::MemoryStore>,
    tag: ribotag::TagId,
    implies: ribotag::TagId,
    locale: &str,
) -> Result<(), EditError> {
    existing_tag(session, tag)?;
    existing_tag(session, implies)?;
    match session.apply(vec![Change::AddImplication { tag, implies }]) {
        Ok(_) => Ok(()),
        Err(ribotag::Error::Vocabulary(ribotag::VocabularyError::ImplicationCycle { .. }))
            if tag == implies =>
        {
            Err(EditError::ImpliesItself {
                tag: shown_name(session, tag, locale),
            })
        }
        Err(ribotag::Error::Vocabulary(ribotag::VocabularyError::ImplicationCycle { .. })) => {
            Err(EditError::ImplicationCycle {
                tag: shown_name(session, tag, locale),
                implies: shown_name(session, implies, locale),
            })
        }
        Err(error) => Err(error.into()),
    }
}

/// Removes the implication when the vocabulary has it.
fn remove_implication_step(
    session: &mut ribotag::Session<ribotag::MemoryStore>,
    tag: ribotag::TagId,
    implies: ribotag::TagId,
) -> Result<(), EditError> {
    existing_tag(session, tag)?;
    existing_tag(session, implies)?;
    if !session
        .store()
        .snapshot()
        .implications
        .iter()
        .any(|edge| edge.tag == tag && edge.implies == implies)
    {
        return Ok(());
    }
    session.apply(vec![Change::RemoveImplication { tag, implies }])?;
    Ok(())
}

/// The body of [`merge_tag`], on a transaction the caller opened.
pub(crate) async fn merge_tag_in(
    tx: &mut crate::WriteTransaction,
    list: ListId,
    from: ribotag::TagId,
    into: ribotag::TagId,
    other_spaces: OtherSpaces,
    locale: &str,
) -> Result<(), EditError> {
    let locale = check_locale(locale)?;
    lock_list(tx, list).await?;
    refuse_builtin(tx, list).await?;
    if other_spaces == OtherSpaces::Refuse {
        let spaces = super::lists::other_spaces_using(tx, list).await?;
        if spaces > 0 {
            return Err(EditError::UsedByOtherSpaces { spaces });
        }
    }
    if from == into {
        return Err(EditError::SameTag { id: from.0 });
    }
    #[cfg(feature = "postgres")]
    let sql = "SELECT id, kind_id FROM list_tags WHERE list_id = $1 AND id IN ($2, $3) FOR UPDATE";
    #[cfg(feature = "sqlite")]
    let sql = "SELECT id, kind_id FROM list_tags WHERE list_id = $1 AND id IN ($2, $3)";
    let rows: Vec<(i64, i64)> = sqlx::query_as(crate::sq(sql))
        .bind(list.0)
        .bind(from.0)
        .bind(into.0)
        .fetch_all(&mut ***tx)
        .await?;
    let kind_of = |tag: ribotag::TagId| {
        rows.iter()
            .find(|(id, _)| *id == tag.0)
            .map(|&(_, kind)| kind)
            .ok_or(EditError::NotInList {
                what: "tag",
                id: tag.0,
            })
    };
    if kind_of(from)? != kind_of(into)? {
        return Err(EditError::MergeAcrossKinds {
            from: read_shown_name(tx, from, &locale).await?,
            into: read_shown_name(tx, into, &locale).await?,
        });
    }

    sqlx::query(crate::sq(
        "UPDATE media_tags
         SET tag_id = $2
         WHERE tag_id = $1
           AND filename NOT IN (
               SELECT filename FROM media_tags WHERE tag_id = $2
           )",
    ))
    .bind(from.0)
    .bind(into.0)
    .execute(&mut ***tx)
    .await?;
    sqlx::query(crate::sq("DELETE FROM media_tags WHERE tag_id = $1"))
        .bind(from.0)
        .execute(&mut ***tx)
        .await?;
    edit_locked_list_in(tx, list, |session| {
        existing_tag(session, from)?;
        existing_tag(session, into)?;
        match session.apply(vec![Change::MergeTag { from, into }]) {
            Ok(_) => Ok(()),
            Err(ribotag::Error::Vocabulary(ribotag::VocabularyError::MergeCycle { .. })) => {
                Err(EditError::MergeCycle {
                    from: shown_name(session, from, &locale),
                    into: shown_name(session, into, &locale),
                })
            }
            Err(error) => Err(error.into()),
        }
    })
    .await?;
    Ok(())
}

/// Merges `from` into `into`, preserving media links without duplicates. A
/// refusal names the tags by their names in `locale`.
pub async fn merge_tag(
    write: &mut crate::authorized::Authorized,
    list: ListId,
    from: ribotag::TagId,
    into: ribotag::TagId,
    other_spaces: OtherSpaces,
    locale: &str,
) -> Result<(), EditError> {
    merge_tag_in(write.tx(), list, from, into, other_spaces, locale).await
}

/// The body of [`delete_tag`], on a transaction the caller opened.
pub(crate) async fn delete_tag_in(
    tx: &mut crate::WriteTransaction,
    list: ListId,
    tag: ribotag::TagId,
    other_spaces: OtherSpaces,
) -> Result<(), EditError> {
    lock_list(tx, list).await?;
    refuse_builtin(tx, list).await?;
    if other_spaces == OtherSpaces::Refuse {
        let spaces = super::lists::other_spaces_using(tx, list).await?;
        if spaces > 0 {
            return Err(EditError::UsedByOtherSpaces { spaces });
        }
    }
    edit_locked_list_in(tx, list, |session| {
        existing_tag(session, tag)?;
        session.apply(vec![Change::DeleteTag { tag }])?;
        Ok(())
    })
    .await?;
    Ok(())
}

/// Deletes a tag and lets the database cascade remove its media links.
pub async fn delete_tag(
    write: &mut crate::authorized::Authorized,
    list: ListId,
    tag: ribotag::TagId,
    other_spaces: OtherSpaces,
) -> Result<(), EditError> {
    delete_tag_in(write.tx(), list, tag, other_spaces).await
}
