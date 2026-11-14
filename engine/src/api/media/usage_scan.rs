//! Which posts name a media file, in their file or their draft, filtered to what the reader may see.

use crate::api::auth::AuthUser;
use crate::api::media::MediaUsage;
use crate::api::{ApiError, access};
use crate::serve::AppState;
use sakka_db::post_documents::{DocumentReader, PostLocation, draft_texts};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

type PostKey = (String, String, String);

pub(super) fn quoted_strings(text: &str) -> impl Iterator<Item = &str> {
    let mut chars = text.char_indices();
    std::iter::from_fn(move || {
        while let Some((start, ch)) = chars.next() {
            if ch != '"' {
                continue;
            }
            while let Some((end, ch)) = chars.next() {
                if ch == '\\' {
                    chars.next();
                } else if ch == '"' {
                    return Some(&text[start + 1..end]);
                }
            }
        }
        None
    })
}

pub(super) fn scan_files(
    content_dir: &Path,
    names: &HashSet<String>,
) -> HashMap<String, BTreeSet<PostKey>> {
    let mut result: HashMap<String, BTreeSet<PostKey>> = HashMap::new();
    for entry in walkdir::WalkDir::new(content_dir)
        .into_iter()
        .filter_map(Result::ok)
    {
        let path = entry.path();
        if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("typ") {
            continue;
        }
        let Ok(relative) = path.strip_prefix(content_dir) else {
            continue;
        };
        let components: Vec<_> = relative.components().collect();
        if components.len() != 3 {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        let Some(slug) = path.file_stem() else {
            continue;
        };
        let key = (
            components[0].as_os_str().to_string_lossy().into_owned(),
            components[1].as_os_str().to_string_lossy().into_owned(),
            slug.to_string_lossy().into_owned(),
        );
        for name in quoted_strings(&text).filter(|name| names.contains(*name)) {
            result
                .entry(name.to_owned())
                .or_default()
                .insert(key.clone());
        }
    }
    result
}

pub(super) async fn visible_keys(
    state: &Arc<AppState>,
    user: &AuthUser,
    keys: &[PostKey],
) -> Result<HashSet<PostKey>, ApiError> {
    let metadata = sakka_db::posts::find_post_metadata_many(&state.pool, keys).await?;
    let mut space_access = HashMap::new();
    let mut candidates: HashMap<String, Vec<_>> = HashMap::new();
    for key in keys {
        let (space, category, slug) = key;
        let Some(meta) = metadata.get(key) else {
            continue;
        };
        let allowed = match space_access.get(space) {
            Some(allowed) => *allowed,
            None => {
                let allowed = access::can_read_space(state, Some(user), space).await?;
                space_access.insert(space.clone(), allowed);
                allowed
            }
        };
        if allowed {
            candidates.entry(space.clone()).or_default().push((
                category.clone(),
                slug.clone(),
                meta.visibility,
                meta.draft || crate::api::posts::is_future_publish_at(meta.publish_at.as_deref()),
            ));
        }
    }
    let mut visible = HashSet::new();
    for (space, posts) in candidates {
        for (category, slug) in
            access::discoverable_post_keys_in_space(state, Some(user), &space, &posts).await?
        {
            visible.insert((space.clone(), category, slug));
        }
    }
    Ok(visible)
}

pub(super) async fn visible_uses(
    state: &Arc<AppState>,
    user: &AuthUser,
    uses: HashMap<String, BTreeMap<PostKey, bool>>,
) -> Result<HashMap<String, Vec<MediaUsage>>, ApiError> {
    let keys: BTreeSet<_> = uses
        .values()
        .flat_map(|posts| posts.keys().cloned())
        .collect();
    let keys: Vec<_> = keys.into_iter().collect();
    let visible = visible_keys(state, user, &keys).await?;
    let titles = sakka_db::posts::find_titles(&state.pool, &keys).await?;
    let mut result = HashMap::new();
    for (name, posts) in uses {
        let mut entries: Vec<_> = posts
            .into_iter()
            .filter(|(key, _)| visible.contains(key))
            .map(|(key, in_draft)| {
                let title = titles.get(&key).cloned().unwrap_or_else(|| key.2.clone());
                MediaUsage {
                    space: key.0,
                    category: key.1,
                    slug: key.2,
                    title,
                    in_draft,
                }
            })
            .collect();
        entries.sort_by(|a, b| {
            (&a.title, &a.space, &a.category, &a.slug).cmp(&(
                &b.title,
                &b.space,
                &b.category,
                &b.slug,
            ))
        });
        result.insert(name, entries);
    }
    Ok(result)
}

pub(super) fn merge(
    files: HashMap<String, BTreeSet<PostKey>>,
    drafts: HashMap<String, BTreeSet<PostKey>>,
) -> HashMap<String, BTreeMap<PostKey, bool>> {
    let mut result: HashMap<String, BTreeMap<PostKey, bool>> = drafts
        .into_iter()
        .map(|(name, keys)| (name, keys.into_iter().map(|key| (key, true)).collect()))
        .collect();
    for (name, keys) in files {
        let posts = result.entry(name).or_default();
        for key in keys {
            posts.insert(key, false);
        }
    }
    result
}

pub(crate) async fn usage_by_name(
    state: &Arc<AppState>,
    user: &AuthUser,
    names: &[String],
) -> Result<HashMap<String, Vec<MediaUsage>>, ApiError> {
    let names: HashSet<_> = names.iter().cloned().collect();
    let content = state.project_dir.join("content");
    let scan_names = names.clone();
    let files = tokio::task::spawn_blocking(move || scan_files(&content, &scan_names))
        .await
        .map_err(ApiError::internal_fault)?;
    let mut drafts: HashMap<String, BTreeSet<PostKey>> = HashMap::new();
    for (location, text) in draft_texts(&state.pool, &DocumentReader::new(user.id), None)
        .await
        .map_err(ApiError::internal_fault)?
    {
        let key = (location.space, location.category, location.slug);
        for name in quoted_strings(&text).filter(|name| names.contains(*name)) {
            drafts
                .entry(name.to_owned())
                .or_default()
                .insert(key.clone());
        }
    }
    visible_uses(state, user, merge(files, drafts)).await
}

pub(super) async fn names_in_post(
    state: &Arc<AppState>,
    user: &AuthUser,
    post: &str,
) -> Result<HashSet<String>, ApiError> {
    let parts: Vec<_> = post.split('/').collect();
    if parts.len() != 3 || parts.iter().any(|part| part.is_empty()) {
        return Err(ApiError::bad_request("post must be space/category/slug"));
    }
    let location = PostLocation {
        space: parts[0].into(),
        category: parts[1].into(),
        slug: parts[2].into(),
    };
    let key = (
        location.space.clone(),
        location.category.clone(),
        location.slug.clone(),
    );
    if !visible_keys(state, user, std::slice::from_ref(&key))
        .await?
        .contains(&key)
    {
        return Ok(HashSet::new());
    }
    let path = state
        .project_dir
        .join("content")
        .join(&location.space)
        .join(&location.category)
        .join(format!("{}.typ", location.slug));
    let mut names = HashSet::new();
    match tokio::fs::read_to_string(path).await {
        Ok(text) => names.extend(quoted_strings(&text).map(str::to_owned)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(ApiError::internal_fault(error)),
    }
    for (_, text) in draft_texts(&state.pool, &DocumentReader::new(user.id), Some(&location))
        .await
        .map_err(ApiError::internal_fault)?
    {
        names.extend(quoted_strings(&text).map(str::to_owned));
    }
    Ok(names)
}
