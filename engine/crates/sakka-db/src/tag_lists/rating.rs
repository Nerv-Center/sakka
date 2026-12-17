//! The built-in Rating tag list seeded into every content database.

use ribotag::{AssignedId, Cardinality, Change, Origin};

use crate::content_references::Connection;

use super::{EditError, ListId};

/// The built-in identifier for the Rating list.
pub const RATING: &str = "rating";

const TAGS: [(&str, &str); 4] = [
    ("general", "General"),
    ("sensitive", "Sensitive"),
    ("questionable", "Questionable"),
    ("explicit", "Explicit"),
];

/// Ensures the built-in Rating list and its four tags exist.
pub async fn ensure(pool: &crate::Pool) -> anyhow::Result<()> {
    let existing =
        sqlx::query_scalar::<_, i64>(crate::sq("SELECT id FROM tag_lists WHERE builtin = $1"))
            .bind(RATING)
            .fetch_optional(pool)
            .await?;
    if existing.is_some() {
        return Ok(());
    }
    let locale = super::rules::site_locale(pool).await?;
    let mut tx = crate::begin_write(pool).await?;
    let now = sakka_content::dates::now_seconds();
    let list = sqlx::query_scalar::<_, i64>(crate::sq(
        "INSERT INTO tag_lists (name, icon, builtin, created_at, updated_at)
         VALUES ('Rating', 'star', $2, $1, $1)
         ON CONFLICT (builtin) DO NOTHING
         RETURNING id",
    ))
    .bind(now)
    .bind(RATING)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(list) = list else {
        tx.commit().await?;
        return Ok(());
    };
    let list = ListId(list);
    let (memory_kind, ids) = super::vocabulary::edit_list_in(&mut tx, list, |session| {
        let applied = session.apply(vec![Change::UpsertKind {
            key: "rating".to_owned(),
            sort: 0,
            cardinality: Cardinality::One,
        }])?;
        let Some(Some(AssignedId::Kind(kind))) = applied.assigned.first().copied() else {
            return Err(EditError::Database(anyhow::anyhow!(
                "Ribotag assigned no kind id for Rating"
            )));
        };
        let group = session.vocabulary().unsorted_group(kind)?;
        let applied = session.apply(
            TAGS.iter()
                .map(|(canonical, _)| Change::CreateTag {
                    kind,
                    group,
                    canonical: (*canonical).to_owned(),
                    origin: Origin::Seed,
                })
                .collect(),
        )?;
        let memory_tags = applied
            .assigned
            .into_iter()
            .map(|assigned| match assigned {
                Some(AssignedId::Tag(tag)) => Ok(tag),
                found => Err(EditError::Database(anyhow::anyhow!(
                    "Ribotag assigned {found:?} for a Rating tag"
                ))),
            })
            .collect::<Result<Vec<_>, EditError>>()?;
        session.apply(
            TAGS.iter()
                .zip(memory_tags.iter().copied())
                .map(|((_, name), tag)| Change::SetName {
                    tag,
                    locale: locale.clone(),
                    name: (*name).to_owned(),
                    origin: Origin::Seed,
                })
                .collect(),
        )?;
        Ok(kind)
    })
    .await?;
    let kind = ids.kind(memory_kind);
    sqlx::query(crate::sq(
        "INSERT INTO tag_kind_names (kind_id, locale, name)
         VALUES ($1, $2, 'Rating')",
    ))
    .bind(kind.0)
    .bind(&locale)
    .execute(&mut **tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Finds the built-in Rating list.
pub async fn rating_list(conn: &mut Connection) -> Result<ListId, sqlx::Error> {
    let id: i64 = sqlx::query_scalar(crate::sq("SELECT id FROM tag_lists WHERE builtin = $1"))
        .bind(RATING)
        .fetch_one(&mut *conn)
        .await?;
    Ok(ListId(id))
}
