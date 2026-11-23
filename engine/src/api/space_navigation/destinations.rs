//! Destination discovery returns bounded summaries, never foreign draft bodies.
use super::*;
use axum::extract::Query;
use sakka_content::navigation::{
    ContentKey, Destination, DestinationPage, DestinationSummary, SpaceSelector,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SearchQuery {
    #[serde(default)]
    q: String,
    kind: Option<String>,
    owner: Option<ContentKey>,
    key: Option<String>,
    cursor: Option<ContentKey>,
    limit: Option<i64>,
}
pub(super) async fn search(
    State(state): State<Arc<AppState>>,
    Path(space): Path<String>,
    Extension(user): Extension<AuthUser>,
    Query(query): Query<SearchQuery>,
) -> Result<Json<DestinationPage>, ApiError> {
    space_portals::authorize(&state, &user, &space).await?;
    if query.q.len() > 256 {
        return Err(ApiError::bad_request("Search is too long"));
    }
    let kind = query.kind.as_deref().unwrap_or("");
    if !matches!(kind, "" | "space" | "page" | "category" | "post") {
        return Err(ApiError::bad_request("Unknown destination type"));
    }
    let owner = sakka_db::content_references::at_address(&state.pool, "space", "", "", &space)
        .await?
        .ok_or_else(|| ApiError::not_found("Space not found"))?;
    let selected_key = match query.key.as_deref() {
        None => String::new(),
        Some("portal") => owner.key.clone(),
        Some(key) => ContentKey::try_from(key.to_owned())
            .map_err(|_| ApiError::bad_request("Invalid destination key"))?
            .as_str()
            .to_owned(),
    };
    let selected = query.owner.as_ref().map(ContentKey::as_str).unwrap_or(
        if kind == "space" || query.key.is_some() {
            ""
        } else {
            &owner.key
        },
    );
    let limit = query.limit.unwrap_or(25).clamp(1, 100) as usize;
    let rows = sakka_db::destinations::search(
        &state.pool,
        &owner.key,
        user.id,
        sakka_db::destinations::Search {
            selected_owner: selected,
            kind,
            query: &query.q,
            cursor: query.cursor.as_ref().map(ContentKey::as_str).unwrap_or(""),
            key: &selected_key,
            limit: (limit + 1) as i64,
        },
    )
    .await?;
    let next_cursor = (rows.len() > limit).then(|| rows[limit - 1].key.clone());
    let mut config = crate::site_config::load(&state.project_dir).await?;
    config.apply_overrides(&sakka_db::settings::get_site_overrides(&state.pool).await?);
    let mut items = vec![];
    for row in rows.into_iter().take(limit) {
        let scheduled = row
            .publish_at
            .as_deref()
            .filter(|s| !s.is_empty())
            .is_some_and(|s| {
                sakka_content::dates::parse_rfc3339(s)
                    .map_or(true, |date| date.is_after(sakka_content::dates::now()))
            });
        if scheduled && row.owner_key != owner.key {
            continue;
        }
        let published = row.published != 0 && !scheduled;
        let scope = if row.owner_key == owner.key {
            SpaceSelector::ThisSpace {}
        } else {
            SpaceSelector::Space {
                key: row.owner_key.try_into()?,
            }
        };
        let base = format!(
            "{}/{}/{}/",
            config.base_url.trim_end_matches('/'),
            sakka_content::content::graph::type_prefix(&row.space_type),
            row.owner_slug
        );
        let key = row.key.try_into()?;
        let (target, url) = match row.kind.as_str() {
            "space" => (Destination::Portal { scope }, base),
            "page" => (
                Destination::Page { scope, key },
                format!("{base}{}/", row.slug),
            ),
            "category" => (
                Destination::Category { scope, key },
                format!("{base}{}/", row.slug),
            ),
            "post" => (
                Destination::Post { scope, key },
                format!("{base}{}/{}/", row.category, row.slug),
            ),
            _ => return Err(ApiError::internal("Invalid destination identity")),
        };
        items.push(DestinationSummary {
            target,
            title: row.title,
            public_url: published.then_some(url),
            published,
        });
    }
    Ok(Json(DestinationPage { items, next_cursor }))
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct SectionDestination {
    pub id: String,
    pub name: String,
    pub fragment: String,
}
pub(super) async fn sections(
    State(state): State<Arc<AppState>>,
    Path((space, key)): Path<(String, String)>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<Vec<SectionDestination>>, ApiError> {
    space_portals::authorize(&state, &user, &space).await?;
    let key = if key == "portal" {
        sakka_db::content_references::at_address(&state.pool, "space", "", "", &space)
            .await?
            .ok_or_else(|| ApiError::not_found("Destination not found"))?
            .key
    } else {
        key
    };
    ContentKey::try_from(key.clone()).map_err(|_| ApiError::not_found("Destination not found"))?;
    let reference = sakka_db::content_references::find(&state.pool, &key)
        .await?
        .filter(|r| r.state == 0)
        .ok_or_else(|| ApiError::not_found("Destination not found"))?;
    let owner_key = if reference.kind == "space" {
        &reference.key
    } else {
        &reference.owner_key
    };
    let owner = sakka_db::content_references::find(&state.pool, owner_key)
        .await?
        .filter(|r| r.state == 0 && r.kind == "space")
        .ok_or_else(|| ApiError::not_found("Destination not found"))?;
    let owner_row = sakka_db::spaces::get(&state.pool, &owner.slug)
        .await?
        .filter(|s| s.visibility.is_listed() || s.slug == space)
        .ok_or_else(|| ApiError::not_found("Destination not found"))?;
    if !matches!(reference.kind.as_str(), "space" | "page") {
        return Err(ApiError::bad_request("This destination has no sections"));
    }
    let Some(document) = sakka_db::destinations::published_document(
        &state.pool,
        &owner_row.slug,
        &reference.kind,
        &key,
    )
    .await?
    else {
        return Ok(Json(vec![]));
    };
    let prefix = if reference.kind == "space" {
        format!("portal-{}-section-", owner.slug)
    } else {
        format!("owned-{key}-section-")
    };
    Ok(Json(
        document
            .all_sections()?
            .into_iter()
            .map(|s| SectionDestination {
                id: s.id.clone(),
                name: s.name.clone(),
                fragment: format!("{prefix}{}", s.id),
            })
            .collect(),
    ))
}
