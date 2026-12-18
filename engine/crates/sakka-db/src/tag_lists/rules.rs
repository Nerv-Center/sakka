//! Shared validation for tag-list edits.

use ribotag::{Kind, KindId, MemoryStore, Session, Tag, TagId};

use crate::content_references::Connection;

use super::{EditError, ListId};

pub(super) const MAX_NAME_CHARS: usize = 200;

pub(super) fn check_text(field: &'static str, text: &str) -> Result<String, EditError> {
    let text = text.trim();
    let has_forbidden_format = text.chars().any(|character| {
        character.is_control()
            || matches!(
                character,
                '\u{2028}' | '\u{2029}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
            )
    });
    if text.is_empty()
        || ribotag::normalize(text).is_empty()
        || text.chars().count() > MAX_NAME_CHARS
        || has_forbidden_format
    {
        return Err(EditError::InvalidText { field });
    }
    Ok(text.to_owned())
}

pub(super) fn check_locale(locale: &str) -> Result<String, EditError> {
    let locale = ribotag::normalize_locale(locale);
    if locale.chars().count() > 35 || locale.chars().any(char::is_control) {
        return Err(EditError::InvalidText { field: "locale" });
    }
    Ok(locale)
}

/// The locale tag names are written and read in: `site.locale` normalised
/// as every tag write normalises it, or `en` when the setting is unset,
/// blank or not a valid locale. Admins can store any value in the setting,
/// so this never fails on it.
pub async fn site_locale(pool: &crate::Pool) -> anyhow::Result<String> {
    let Some(locale) = crate::settings::get(pool, crate::settings::SITE_LOCALE).await? else {
        return Ok("en".to_owned());
    };
    if locale.trim().is_empty() {
        return Ok("en".to_owned());
    }
    Ok(check_locale(&locale).unwrap_or_else(|_| "en".to_owned()))
}

pub(super) async fn list_builtin(
    conn: &mut Connection,
    list: ListId,
) -> Result<Option<String>, EditError> {
    let builtin = sqlx::query_scalar::<_, Option<String>>(crate::sq(
        "SELECT builtin FROM tag_lists WHERE id = $1",
    ))
    .bind(list.0)
    .fetch_optional(&mut *conn)
    .await?;
    builtin.ok_or(EditError::UnknownList(list))
}

pub(super) async fn refuse_builtin(conn: &mut Connection, list: ListId) -> Result<(), EditError> {
    if list_builtin(conn, list).await?.is_some() {
        return Err(EditError::Builtin);
    }
    Ok(())
}

pub(super) fn existing_tag(session: &Session<MemoryStore>, tag: TagId) -> Result<Tag, EditError> {
    session
        .vocabulary()
        .tag(tag)
        .cloned()
        .ok_or(EditError::NotInList {
            what: "tag",
            id: tag.0,
        })
}

pub(super) fn existing_kind(
    session: &Session<MemoryStore>,
    kind: KindId,
) -> Result<Kind, EditError> {
    session
        .vocabulary()
        .kind(kind)
        .cloned()
        .ok_or(EditError::NotInList {
            what: "kind",
            id: kind.0,
        })
}

pub(super) fn tag_name_taken(
    session: &Session<MemoryStore>,
    kind: KindId,
    name: &str,
    except: Option<TagId>,
) -> bool {
    let normalized = ribotag::normalize(name);
    session
        .vocabulary()
        .tag_by_canonical(kind, &normalized)
        .is_some_and(|tag| Some(tag) != except)
        || session
            .vocabulary()
            .tags_named(kind, &normalized)
            .into_iter()
            .any(|tag| Some(tag) != except)
}

/// The name the list editor shows for a tag, as the read queries pick it: its
/// name in `locale`, else its English name, else its canonical name.
pub(super) fn shown_name(session: &Session<MemoryStore>, tag: TagId, locale: &str) -> String {
    let vocabulary = session.vocabulary();
    let names = vocabulary.names(tag);
    [locale, "en"]
        .iter()
        .find_map(|wanted| names.iter().find(|(name_locale, _)| name_locale == wanted))
        .map(|(_, name)| (*name).to_owned())
        .or_else(|| vocabulary.tag(tag).map(|row| row.canonical.clone()))
        .unwrap_or_default()
}

/// [`shown_name`] read from the stored rows, for a check that runs before the
/// list is loaded.
pub(super) async fn read_shown_name(
    conn: &mut Connection,
    tag: TagId,
    locale: &str,
) -> Result<String, EditError> {
    let name = sqlx::query_scalar(crate::sq(
        "SELECT COALESCE(n.name, en.name, t.canonical)
         FROM list_tags t
         LEFT JOIN list_tag_names n ON n.tag_id = t.id AND n.locale = $2
         LEFT JOIN list_tag_names en ON en.tag_id = t.id AND en.locale = 'en'
         WHERE t.id = $1",
    ))
    .bind(tag.0)
    .bind(locale)
    .fetch_one(&mut *conn)
    .await?;
    Ok(name)
}
