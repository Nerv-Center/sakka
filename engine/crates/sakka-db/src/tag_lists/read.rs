//! Reads for the tag list pages and the list editor. Names come in the given
//! locale (normalised as writes normalise it), then in `en`, then as the
//! canonical name. Text search matches anywhere in a name, lowercasing both
//! sides in SQL (SQLite lowercases ASCII letters only), matches canonical
//! names against the text normalised as they are stored, and matches other
//! names in the given locale and in `en`. The editor's alias list shows the given
//! locale only, the locale alias writes use.

use std::collections::HashMap;

use ribotag::KindId;
use sqlx::QueryBuilder;

use crate::content_references::Connection;

use super::ListId;
use super::kinds::KindHue;
use super::lists::{ListRef, ListRefRow, list_ref};

/// Finds one list by id.
pub async fn find_list(
    conn: &mut Connection,
    list: ListId,
) -> Result<Option<ListRef>, sqlx::Error> {
    let row = sqlx::query_as::<_, ListRefRow>(crate::sq(
        "SELECT id, name, icon, owner_space, builtin, offered_to_all
         FROM tag_lists WHERE id = $1",
    ))
    .bind(list.0)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.map(list_ref))
}

/// Counts the tags in one list.
pub async fn tag_count(conn: &mut Connection, list: ListId) -> Result<u64, sqlx::Error> {
    let count: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM list_tags WHERE list_id = $1",
    ))
    .bind(list.0)
    .fetch_one(&mut *conn)
    .await?;
    Ok(u64::try_from(count).unwrap_or(0))
}

/// Lists every space a list is offered to.
pub async fn offers(conn: &mut Connection, list: ListId) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(crate::sq(
        "SELECT space FROM tag_list_offers WHERE list_id = $1 ORDER BY space",
    ))
    .bind(list.0)
    .fetch_all(&mut *conn)
    .await
}

/// Lists every space that has attached a list.
pub async fn attachments(conn: &mut Connection, list: ListId) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(crate::sq(
        "SELECT space FROM tag_list_attachments WHERE list_id = $1 ORDER BY space",
    ))
    .bind(list.0)
    .fetch_all(&mut *conn)
    .await
}

/// Lists instance or explicitly offered lists that a space may add.
pub async fn offered_lists(
    conn: &mut Connection,
    space: &str,
) -> Result<Vec<ListRef>, sqlx::Error> {
    let rows = sqlx::query_as::<_, ListRefRow>(crate::sq(
        "SELECT l.id, l.name, l.icon, l.owner_space, l.builtin, l.offered_to_all
         FROM tag_lists l
         WHERE l.builtin IS NULL
           AND (l.owner_space IS NULL OR l.owner_space <> $1)
           AND (EXISTS (SELECT 1 FROM tag_list_offers o
                        WHERE o.list_id = l.id AND o.space = $1)
                OR (l.owner_space IS NULL AND l.offered_to_all))
           AND NOT EXISTS (SELECT 1 FROM tag_list_attachments a
                           WHERE a.list_id = l.id AND a.space = $1)
         ORDER BY l.name, l.id",
    ))
    .bind(space)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows.into_iter().map(list_ref).collect())
}

/// Counts the distinct files in one space carrying a list tag.
pub async fn items_in_space(
    conn: &mut Connection,
    list: ListId,
    space: &str,
) -> Result<u64, sqlx::Error> {
    let count: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(DISTINCT filename) FROM media_tags WHERE list_id = $1 AND space = $2",
    ))
    .bind(list.0)
    .bind(space)
    .fetch_one(&mut *conn)
    .await?;
    Ok(u64::try_from(count).unwrap_or(0))
}

#[derive(Debug, sqlx::FromRow)]
struct KindRow {
    id: i64,
    key: String,
    name: String,
    hue: String,
    cardinality: String,
    sort: i64,
    tags: i64,
}

/// One kind of a list, for the editor.
#[derive(Debug)]
pub struct KindInfo {
    pub id: ribotag::KindId,
    pub key: String,
    pub name: String,
    pub hue: KindHue,
    pub cardinality: ribotag::Cardinality,
    pub sort: i64,
    /// Tags of this kind.
    pub tags: u64,
}

/// Lists a list's kinds with their localized names and tag counts.
pub async fn kinds(
    conn: &mut Connection,
    list: ListId,
    locale: &str,
) -> Result<Vec<KindInfo>, sqlx::Error> {
    let locale = ribotag::normalize_locale(locale);
    let rows = sqlx::query_as::<_, KindRow>(crate::sq(
        "SELECT k.id, k.key, COALESCE(n.name, en.name, k.key) AS name, k.hue,
                k.cardinality, k.sort,
                (SELECT COUNT(*) FROM list_tags t WHERE t.kind_id = k.id) AS tags
         FROM tag_kinds k
         LEFT JOIN tag_kind_names n ON n.kind_id = k.id AND n.locale = $2
         LEFT JOIN tag_kind_names en ON en.kind_id = k.id AND en.locale = 'en'
         WHERE k.list_id = $1
         ORDER BY k.sort, k.id",
    ))
    .bind(list.0)
    .bind(&locale)
    .fetch_all(&mut *conn)
    .await?;
    rows.into_iter()
        .map(|row| {
            let hue = KindHue::parse(&row.hue).ok_or_else(|| {
                sqlx::Error::Decode(anyhow::anyhow!("tag_kinds row {}: invalid hue", row.id).into())
            })?;
            let cardinality = ribotag::Cardinality::parse(&row.cardinality).ok_or_else(|| {
                sqlx::Error::Decode(
                    anyhow::anyhow!("tag_kinds row {}: invalid cardinality", row.id).into(),
                )
            })?;
            Ok(KindInfo {
                id: ribotag::KindId(row.id),
                key: row.key,
                name: row.name,
                hue,
                cardinality,
                sort: row.sort,
                tags: u64::try_from(row.tags).unwrap_or(0),
            })
        })
        .collect()
}

/// A tag search and page request.
pub struct TagQuery<'a> {
    pub q: &'a str,
    pub kind: Option<ribotag::KindId>,
    pub offset: u64,
    pub limit: u64,
}

/// A tag another tag implies directly.
#[derive(Debug, PartialEq, Eq)]
pub struct ImpliedTag {
    pub id: ribotag::TagId,
    pub kind: ribotag::KindId,
    pub name: String,
}

/// One tag of a list, for the editor's Tags tab.
#[derive(Debug)]
pub struct TagInfo {
    pub id: ribotag::TagId,
    pub kind: ribotag::KindId,
    pub name: String,
    pub canonical: String,
    /// Other names in the locale, ordered by name.
    pub aliases: Vec<String>,
    /// Tags this one implies directly, ordered by name.
    pub implies: Vec<ImpliedTag>,
    /// Media files carrying the tag, in every space.
    pub media_items: u64,
}

/// A page of matching tags.
#[derive(Debug)]
pub struct TagPage {
    /// Tags matching the query, before paging.
    pub total: u64,
    pub tags: Vec<TagInfo>,
}

/// The most rows one tag search or option lookup returns, whatever the
/// caller asks for. It also bounds the per-page `IN (...)` lists below the
/// bind-parameter limits of both databases.
pub const MAX_PAGE: u64 = 500;

/// Escapes `!`, `%` and `_` for `LIKE ... ESCAPE '!'`.
fn escaped_search(text: &str) -> String {
    text.trim()
        .replace('!', "!!")
        .replace('%', "!%")
        .replace('_', "!_")
}

/// The `LIKE` patterns one search text becomes.
struct Search {
    /// For names and other names. Both sides are folded with SQL `LOWER`,
    /// so the pattern folds exactly as the column does on each database.
    text: String,
    /// For canonical names: the text normalised the way canonical names are
    /// stored (lowercase, separators as one `_`), so it needs no folding.
    /// `None` when the text normalises to nothing, which would match every
    /// tag.
    canonical: Option<String>,
}

impl Search {
    /// `None` for blank text.
    fn new(q: &str) -> Option<Self> {
        let escaped = escaped_search(q);
        if escaped.is_empty() {
            return None;
        }
        let canonical = ribotag::normalize(q);
        Some(Self {
            text: format!("%{escaped}%"),
            canonical: (!canonical.is_empty()).then(|| format!("%{}%", escaped_search(&canonical))),
        })
    }
}

/// Pushes `(<shown name matches> OR <canonical name matches>)`.
fn push_name_match(query: &mut QueryBuilder<crate::Db>, search: &Search) {
    query
        .push("(LOWER(COALESCE(n.name, en.name, t.canonical)) LIKE LOWER(")
        .push_bind(search.text.clone())
        .push(") ESCAPE '!'");
    if let Some(canonical) = &search.canonical {
        query
            .push(" OR t.canonical LIKE ")
            .push_bind(canonical.clone())
            .push(" ESCAPE '!'");
    }
    query.push(")");
}

/// Pushes the condition that an other name of `t`, in `locale` or `en`,
/// matches.
fn push_other_name_match(query: &mut QueryBuilder<crate::Db>, locale: &str, search: &Search) {
    query
        .push("o.tag_id = t.id AND o.locale IN (")
        .push_bind(locale.to_owned())
        .push(", 'en') AND LOWER(o.name) LIKE LOWER(")
        .push_bind(search.text.clone())
        .push(") ESCAPE '!'");
}

/// Pushes `(<name matches> OR <an other name matches>)`.
fn push_match(query: &mut QueryBuilder<crate::Db>, locale: &str, search: &Search) {
    query.push("(");
    push_name_match(query, search);
    query.push(" OR EXISTS (SELECT 1 FROM list_tag_other_names o WHERE ");
    push_other_name_match(query, locale, search);
    query.push("))");
}

fn push_tag_condition(
    query: &mut QueryBuilder<crate::Db>,
    list: ListId,
    kind: Option<KindId>,
    locale: &str,
    search: Option<&Search>,
) {
    query.push("t.list_id = ").push_bind(list.0);
    if let Some(kind) = kind {
        query.push(" AND t.kind_id = ").push_bind(kind.0);
    }
    if let Some(search) = search {
        query.push(" AND ");
        push_match(query, locale, search);
    }
}

#[derive(Debug, sqlx::FromRow)]
struct TagRow {
    id: i64,
    kind_id: i64,
    canonical: String,
    name: String,
}

#[derive(Debug, sqlx::FromRow)]
struct OtherNameRow {
    tag_id: i64,
    name: String,
}

#[derive(Debug, sqlx::FromRow)]
struct ImplicationRow {
    tag_id: i64,
    implies_tag_id: i64,
    kind_id: i64,
    name: String,
}

#[derive(Debug, sqlx::FromRow)]
struct CountRow {
    tag_id: i64,
    count: i64,
}

/// Searches and pages the tags of one list.
pub async fn search_tags(
    conn: &mut Connection,
    list: ListId,
    locale: &str,
    query: TagQuery<'_>,
) -> Result<TagPage, sqlx::Error> {
    let locale = ribotag::normalize_locale(locale);
    let search = Search::new(query.q);

    let mut total_query = QueryBuilder::<crate::Db>::new(
        "SELECT COUNT(*) FROM list_tags t
         LEFT JOIN list_tag_names n ON n.tag_id = t.id AND n.locale = ",
    );
    total_query
        .push_bind(locale.clone())
        .push(" LEFT JOIN list_tag_names en ON en.tag_id = t.id AND en.locale = 'en' WHERE ");
    push_tag_condition(&mut total_query, list, query.kind, &locale, search.as_ref());
    let total: i64 = total_query
        .build_query_scalar::<i64>()
        .fetch_one(&mut *conn)
        .await?;

    let mut page_query = QueryBuilder::<crate::Db>::new(
        "SELECT t.id, t.kind_id, t.canonical,
                COALESCE(n.name, en.name, t.canonical) AS name
         FROM list_tags t
         LEFT JOIN list_tag_names n ON n.tag_id = t.id AND n.locale = ",
    );
    page_query
        .push_bind(locale.clone())
        .push(" LEFT JOIN list_tag_names en ON en.tag_id = t.id AND en.locale = 'en' WHERE ");
    push_tag_condition(&mut page_query, list, query.kind, &locale, search.as_ref());
    page_query
        .push(" ORDER BY LOWER(COALESCE(n.name, en.name, t.canonical)), t.id LIMIT ")
        .push_bind(i64::try_from(query.limit.min(MAX_PAGE)).unwrap_or(0))
        .push(" OFFSET ")
        .push_bind(i64::try_from(query.offset).unwrap_or(i64::MAX));
    let page_rows: Vec<TagRow> = page_query.build_query_as().fetch_all(&mut *conn).await?;
    if page_rows.is_empty() {
        return Ok(TagPage {
            total: u64::try_from(total).unwrap_or(0),
            tags: Vec::new(),
        });
    }

    let ids: Vec<i64> = page_rows.iter().map(|row| row.id).collect();
    let mut names_query = QueryBuilder::<crate::Db>::new(
        "SELECT tag_id, name FROM list_tag_other_names WHERE locale = ",
    );
    names_query
        .push_bind(locale.clone())
        .push(" AND tag_id IN (");
    for (index, id) in ids.iter().enumerate() {
        if index != 0 {
            names_query.push(", ");
        }
        names_query.push_bind(*id);
    }
    names_query.push(") ORDER BY name");
    let names: Vec<OtherNameRow> = names_query.build_query_as().fetch_all(&mut *conn).await?;
    let mut aliases: HashMap<i64, Vec<String>> = HashMap::new();
    for row in names {
        aliases.entry(row.tag_id).or_default().push(row.name);
    }

    let mut implications_query = QueryBuilder::<crate::Db>::new(
        "SELECT i.tag_id, i.implies_tag_id, t.kind_id,
                COALESCE(n.name, en.name, t.canonical) AS name
         FROM list_tag_implications i
         JOIN list_tags t ON t.id = i.implies_tag_id
         LEFT JOIN list_tag_names n ON n.tag_id = t.id AND n.locale = ",
    );
    implications_query.push_bind(locale.clone()).push(
        " LEFT JOIN list_tag_names en ON en.tag_id = t.id AND en.locale = 'en' WHERE i.tag_id IN (",
    );
    for (index, id) in ids.iter().enumerate() {
        if index != 0 {
            implications_query.push(", ");
        }
        implications_query.push_bind(*id);
    }
    implications_query.push(") ORDER BY name, i.implies_tag_id");
    let implication_rows: Vec<ImplicationRow> = implications_query
        .build_query_as()
        .fetch_all(&mut *conn)
        .await?;
    let mut implications: HashMap<i64, Vec<ImpliedTag>> = HashMap::new();
    for row in implication_rows {
        implications
            .entry(row.tag_id)
            .or_default()
            .push(ImpliedTag {
                id: ribotag::TagId(row.implies_tag_id),
                kind: ribotag::KindId(row.kind_id),
                name: row.name,
            });
    }

    let mut counts_query = QueryBuilder::<crate::Db>::new(
        "SELECT tag_id, COUNT(*) AS count FROM media_tags WHERE tag_id IN (",
    );
    for (index, id) in ids.iter().enumerate() {
        if index != 0 {
            counts_query.push(", ");
        }
        counts_query.push_bind(*id);
    }
    counts_query.push(") GROUP BY tag_id");
    let count_rows: Vec<CountRow> = counts_query.build_query_as().fetch_all(&mut *conn).await?;
    let counts: HashMap<i64, u64> = count_rows
        .into_iter()
        .map(|row| (row.tag_id, u64::try_from(row.count).unwrap_or(0)))
        .collect();

    let tags = page_rows
        .into_iter()
        .map(|row| TagInfo {
            id: ribotag::TagId(row.id),
            kind: ribotag::KindId(row.kind_id),
            name: row.name,
            canonical: row.canonical,
            aliases: aliases.remove(&row.id).unwrap_or_default(),
            implies: implications.remove(&row.id).unwrap_or_default(),
            media_items: counts.get(&row.id).copied().unwrap_or(0),
        })
        .collect();
    Ok(TagPage {
        total: u64::try_from(total).unwrap_or(0),
        tags,
    })
}

/// A tag offered while typing in a media item's Add tag field.
#[derive(Debug)]
pub struct TagOption {
    pub tag: ribotag::TagId,
    pub list: ListId,
    pub kind: ribotag::KindId,
    pub hue: KindHue,
    pub name: String,
    /// The other name that matched, when the name and canonical name did not.
    pub alias: Option<String>,
}

#[derive(Debug, sqlx::FromRow)]
struct TagOptionRow {
    id: i64,
    list_id: i64,
    kind_id: i64,
    hue: String,
    name: String,
    alias: Option<String>,
}

/// Finds tags in the selected lists for an Add tag field. Tags that every
/// file in `carried_by_all` already carries are left out before `limit`
/// applies, so each option adds a tag to at least one of those files.
pub async fn tag_options(
    conn: &mut Connection,
    lists: &[ListId],
    locale: &str,
    q: &str,
    limit: u64,
    carried_by_all: &[String],
) -> Result<Vec<TagOption>, sqlx::Error> {
    let locale = ribotag::normalize_locale(locale);
    if lists.is_empty() {
        return Ok(Vec::new());
    }
    let Some(search) = Search::new(q) else {
        return Ok(Vec::new());
    };
    let prefix = format!("{}%", escaped_search(q));
    let mut query = QueryBuilder::<crate::Db>::new(
        "SELECT t.id, t.list_id, t.kind_id, k.hue,
                COALESCE(n.name, en.name, t.canonical) AS name,
                CASE WHEN ",
    );
    push_name_match(&mut query, &search);
    query.push(" THEN NULL ELSE (SELECT MIN(o.name) FROM list_tag_other_names o WHERE ");
    push_other_name_match(&mut query, &locale, &search);
    query
        .push(
            ") END AS alias
         FROM list_tags t
         JOIN tag_kinds k ON k.id = t.kind_id AND k.list_id = t.list_id
         LEFT JOIN list_tag_names n ON n.tag_id = t.id AND n.locale = ",
        )
        .push_bind(locale.clone())
        .push(
            " LEFT JOIN list_tag_names en ON en.tag_id = t.id AND en.locale = 'en'
         WHERE t.list_id IN (",
        );
    for (index, list) in lists.iter().enumerate() {
        if index != 0 {
            query.push(", ");
        }
        query.push_bind(list.0);
    }
    query.push(") AND ");
    push_match(&mut query, &locale, &search);
    let mut files: Vec<&str> = carried_by_all.iter().map(String::as_str).collect();
    files.sort_unstable();
    files.dedup();
    if !files.is_empty() {
        query.push(" AND t.id NOT IN (SELECT m.tag_id FROM media_tags m WHERE m.filename IN (");
        for (index, filename) in files.iter().enumerate() {
            if index != 0 {
                query.push(", ");
            }
            query.push_bind(filename.to_string());
        }
        query
            .push(") GROUP BY m.tag_id HAVING COUNT(*) = ")
            .push_bind(i64::try_from(files.len()).unwrap_or(i64::MAX))
            .push(")");
    }
    query
        .push(" ORDER BY CASE WHEN LOWER(COALESCE(n.name, en.name, t.canonical)) LIKE LOWER(")
        .push_bind(prefix)
        .push(
            ") ESCAPE '!' THEN 0 ELSE 1 END,
                LOWER(COALESCE(n.name, en.name, t.canonical)), t.id LIMIT ",
        )
        .push_bind(i64::try_from(limit.min(MAX_PAGE)).unwrap_or(0));
    let rows: Vec<TagOptionRow> = query.build_query_as().fetch_all(&mut *conn).await?;
    rows.into_iter()
        .map(|row| {
            let hue = KindHue::parse(&row.hue).ok_or_else(|| {
                sqlx::Error::Decode(
                    anyhow::anyhow!("tag_kinds row {}: invalid hue", row.kind_id).into(),
                )
            })?;
            Ok(TagOption {
                tag: ribotag::TagId(row.id),
                list: ListId(row.list_id),
                kind: ribotag::KindId(row.kind_id),
                hue,
                name: row.name,
                alias: row.alias,
            })
        })
        .collect()
}

/// Whether `kind` is a kind of `list`.
pub async fn kind_in_list(
    conn: &mut Connection,
    list: ListId,
    kind: KindId,
) -> Result<bool, sqlx::Error> {
    let found: Option<i64> = sqlx::query_scalar(crate::sq(
        "SELECT id FROM tag_kinds WHERE id = $1 AND list_id = $2",
    ))
    .bind(kind.0)
    .bind(list.0)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(found.is_some())
}

/// Whether every id in `tags` is a tag of `list`. An empty slice is true.
pub async fn tags_in_list(
    conn: &mut Connection,
    list: ListId,
    tags: &[ribotag::TagId],
) -> Result<bool, sqlx::Error> {
    let wanted: std::collections::BTreeSet<i64> = tags.iter().map(|tag| tag.0).collect();
    if wanted.is_empty() {
        return Ok(true);
    }
    let mut query =
        QueryBuilder::<crate::Db>::new("SELECT COUNT(*) FROM list_tags WHERE list_id = ");
    query.push_bind(list.0).push(" AND id IN (");
    for (index, id) in wanted.iter().enumerate() {
        if index != 0 {
            query.push(", ");
        }
        query.push_bind(*id);
    }
    query.push(")");
    let found: i64 = query.build_query_scalar().fetch_one(&mut *conn).await?;
    Ok(usize::try_from(found).is_ok_and(|found| found == wanted.len()))
}
