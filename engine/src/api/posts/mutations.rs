//! Authenticated post creation and editing, including parent validation and indexing.
use crate::api::posts::*;
use sakka_content::content::post_visibility::PostVisibility;

fn validate_publication_date(value: &str) -> Result<(), ApiError> {
    if sakka_content::publication_date::parse(value).is_none() {
        return Err(ApiError::bad_request(
            "Publication date must be YYYY-MM-DD or an ISO timestamp with a timezone",
        ));
    }
    Ok(())
}

/// The visibility a request asks for: exactly `public`, `unlisted` or `private`.
fn parse_requested_visibility(value: &str) -> Result<PostVisibility, ApiError> {
    PostVisibility::parse(value)
        .ok_or_else(|| ApiError::bad_request("Visibility must be public, unlisted or private"))
}

/// Validate the `parent_category` / `parent_slug` pair before a post is
/// written.
///
/// Rules enforced:
///   1. Both fields must be supplied together or both omitted (mixed → 400).
///   2. Self-reference: a post cannot be its own parent (400).
///   3. Parent exists on disk — 404 if the parent `.typ` file is absent.
///   4. Cycle detection: walk the would-be parent's DB ancestry; if the chain
///      reaches `(category, slug)`, the assignment would create a cycle (409).
///      Comparison is always (category, slug) pair — not slug alone — because
///      two posts in different categories may share the same slug.
pub(super) async fn validate_parent_assignment(
    state: &AppState,
    space: &str,
    category: &str,
    slug: &str,
    parent_category: Option<&str>,
    parent_slug: Option<&str>,
) -> Result<(), ApiError> {
    match (parent_category, parent_slug) {
        (Some(pc), Some(ps)) => {
            // 1. Self-reference (compare both category AND slug)
            if pc == category && ps == slug {
                return Err(ApiError::bad_request(
                    "A post cannot reference itself as parent",
                ));
            }
            // 2. Parent exists on disk
            let parent_path = state
                .project_dir
                .join("content")
                .join(space)
                .join(pc)
                .join(format!("{}.typ", ps));
            if !parent_path.exists() {
                return Err(ApiError::not_found(format!(
                    "Parent post not found: {}/{}/{}",
                    space, pc, ps
                )));
            }
            // 3. Cycle detection — walk would-be parent's ancestry; if the
            //    chain reaches (category, slug), reject. Compare BOTH fields.
            let chain = sakka_db::posts::walk_ancestors(&state.pool, space, pc, ps).await?;
            if chain.iter().any(|(c, s)| c == category && s == slug) {
                return Err(ApiError::conflict(format!(
                    "Parent assignment would create a cycle through '{}/{}'",
                    category, slug,
                )));
            }
            Ok(())
        }
        (None, None) => {
            // Top-level page — no parent, always valid.
            Ok(())
        }
        _ => Err(ApiError::bad_request(
            "Choose both a parent category and a parent page, or neither.",
        )),
    }
}

pub async fn create(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, category)): Path<(String, String)>,
    headers: HeaderMap,
    Json(payload): Json<CreatePost>,
) -> Result<Json<PostInfo>, ApiError> {
    crate::api::mutation::run(async move {
        require_content_creator(&auth_user)?;
        validate_slug(&space)?;
        validate_slug(&category)?;
        require_space_write(&state.pool, &auth_user, &space).await?;

        let slug = match &payload.slug {
            Some(s) if !s.is_empty() => {
                let s = slug::slugify(s);
                if s.is_empty() {
                    return Err(ApiError::bad_request(
                        "Slug resolves to empty after sanitization",
                    ));
                }
                s
            }
            _ => slug::slugify(&payload.title),
        };
        validate_slug(&slug)?;
        managed::require_legacy_write(&state, &auth_user, &space, &category, &slug).await?;

        let cat_dir = state
            .project_dir
            .join("content")
            .join(&space)
            .join(&category);

        if !cat_dir.exists() {
            return Err(ApiError::not_found(format!(
                "Category '{}/{}' not found",
                space, category
            )));
        }

        let path = cat_dir.join(format!("{}.typ", slug));
        if path.exists() {
            return Err(ApiError::conflict(format!(
                "Post '{}' already exists",
                slug
            )));
        }

        // ── Wiki hierarchy validation ────────────────────────────────────────────
        validate_parent_assignment(
            &state,
            &space,
            &category,
            &slug,
            payload.parent_category.as_deref().filter(|s| !s.is_empty()),
            payload.parent_slug.as_deref().filter(|s| !s.is_empty()),
        )
        .await?;

        let today = payload
            .date
            .clone()
            .unwrap_or_else(|| chrono::Local::now().format("%Y-%m-%d").to_string());
        validate_publication_date(&today)?;
        let tags = payload.tags.unwrap_or_default();
        let draft = payload.draft.unwrap_or(true);

        // Resolve visibility: payload > space default > instance default > public.
        // The DB `spaces` row is authoritative; `_space.toml` is a generated/legacy
        // artifact that can drift, so the post-create default reads the DB row
        // to keep the create default aligned with everything that renders. A
        // stored default is read like a stored post visibility, so one that is
        // not public, unlisted or private gives a private post.
        let visibility = match payload.visibility.as_deref() {
            Some(requested) => parse_requested_visibility(requested)?,
            None => {
                let space_default = sakka_db::spaces::get(&state.pool, &space)
                    .await
                    .ok()
                    .flatten()
                    .and_then(|row| row.default_visibility);
                let default = match space_default {
                    Some(value) => Some(value),
                    None => sakka_db::settings::get(
                        &state.pool,
                        sakka_db::settings::SITE_DEFAULT_VISIBILITY,
                    )
                    .await
                    .ok()
                    .flatten()
                    .filter(|value| !value.is_empty()),
                };
                default.map_or(PostVisibility::Public, |value| {
                    PostVisibility::from_stored(&value)
                })
            }
        };

        // Use proper TOML serialization (prevents injection)
        let fm = Frontmatter {
            title: payload.title.clone(),
            date: today.clone(),
            tags: tags.clone(),
            summary: payload.summary.clone(),
            byline: normalize_byline(payload.byline.as_deref())?,
            draft,
            content_type: "post".to_string(),
            refs: vec![],
            series: None,
            episode: None,
            deleted_at: None,
            publish_at: payload.publish_at,
            visibility,
            sticky: payload.sticky.unwrap_or(false),
            parent_category: payload.parent_category.filter(|s| !s.is_empty()),
            parent_slug: payload.parent_slug.filter(|s| !s.is_empty()),
            license: payload.license.filter(|s| !s.is_empty()),
            cover: payload.cover.filter(|s| !s.is_empty()),
        };
        let codename = sakka_db::spaces::get(&state.pool, &space)
            .await?
            .and_then(|row| row.git_remote);
        let head_before =
            crate::api::posts::mirror_head::before(&state.project_dir, codename.as_deref()).await;
        let content = serialize_post(&fm, &payload.body)?;
        // author_id: treat id=0 as "no real author" (machine/dev admin, no DB record).
        let author_id = if auth_user.id != 0 {
            Some(auth_user.id)
        } else {
            None
        };
        let mut tx = crate::api::begin_content_write(
            &state.pool,
            &headers,
            state.is_https,
            &auth_user,
            &space,
            None,
        )
        .await?;
        tokio::task::spawn_blocking({
            let path = path.clone();
            move || write_new_source(&path, content.as_bytes())
        })
        .await??;
        let committed = async {
            sakka_db::posts::upsert_in(
                &mut tx,
                &sakka_db::posts::row_from_fm(&space, &category, &slug, &fm, &path, author_id),
            )
            .await?;
            tx.commit().await?;
            Ok::<_, anyhow::Error>(())
        }
        .await;
        if let Err(error) = committed {
            tokio::fs::remove_file(&path).await.map_err(|undo| {
                ApiError::internal_logged("Could not create the post. The changes may be incomplete. Check the server log for details.", format!(
                    "Post create failed: {error}; source cleanup failed: {undo}"
                ))
            })?;
            return Err(error.into());
        }

        // Record this user as a contributor for the newly-created post.
        if auth_user.id != 0 {
            let host = state.instance_host.as_deref().unwrap_or("");
            let identity = crate::api::local_identity(&auth_user.username, host);
            if let Err(e) = sakka_db::post_contributors::record_edit(
                &state.pool,
                &space,
                &category,
                &slug,
                &identity,
                Some(auth_user.id),
                Some(&auth_user.username),
                chrono::Utc::now().timestamp(),
            )
            .await
            {
                eprintln!("post_contributors write failed (create): {}", e);
            }
        }

        let _ = sakka_db::audit::log(
            &state.pool,
            Some(auth_user.id).filter(|&id| id != 0),
            sakka_db::audit::actions::POST_CREATE,
            Some("post"),
            Some(&format!("{}/{}/{}", space, category, slug)),
            None,
            None,
        )
        .await;

        let rel = format!("content/{}/{}/{}.typ", space, category, slug);
        crate::api::commit_for_space(
            &state,
            &space,
            vec![rel],
            format!("Create {}/{}/{}", space, category, slug),
        )
        .await;

        // The queue can combine a deletion and this creation into one Git commit.
        // Record that new commit as the owner's first readable revision, rather
        // than inferring ownership from the reused filename.
        if let Some(codename) = codename.as_deref()
            && auth_user.id != 0
        {
            let repo_rel = format!("{space}/{category}/{slug}.typ");
            let project_dir = &state.project_dir;
            let before = head_before.as_ref();
            if let Some(head_after) =
                crate::api::posts::mirror_head::after(project_dir, codename, &repo_rel, before).await
            {
                sakka_db::posts::record_history_start(
                    &state.pool,
                    &space,
                    &category,
                    &slug,
                    &head_after,
                    auth_user.id,
                )
                .await?;
            }
        }

        // Rebuild so the post is immediately live (serialized via BuildQueue)
        state.build_queue.build_background();

        let mut info = post_info(slug, &fm);
        info.modified = read_post_mtime(&path);
        Ok(Json(info))
    })
    .await
}

pub async fn update(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, category, slug)): Path<(String, String, String)>,
    headers: HeaderMap,
    Json(payload): Json<UpdatePost>,
) -> Result<Json<PostInfo>, ApiError> {
    crate::api::mutation::run(async move {
        validate_slug(&space)?;
        validate_slug(&category)?;
        validate_slug(&slug)?;
        managed::require_legacy_write(&state, &auth_user, &space, &category, &slug).await?;

        let author_id = sakka_db::posts::find_author_id(&state.pool, &space, &category, &slug).await?;
        require_owner_or_admin(&auth_user, author_id)?;
        require_space_write(&state.pool, &auth_user, &space).await?;

        let path = state
            .project_dir
            .join("content")
            .join(&space)
            .join(&category)
            .join(format!("{}.typ", slug));

        if !path.exists() {
            return Err(ApiError::not_found(format!(
                "Post not found: {}/{}/{}",
                space, category, slug
            )));
        }

        let raw = tokio::fs::read_to_string(&path).await?;
        let (mut fm, mut body) = parse_frontmatter(&raw)?;
        let was_publicly_readable = !fm.draft
            && fm.visibility.is_readable_without_grant()
            && !sakka_content::content::graph::is_future_publish_at(&fm);

        let mut changes: Vec<&str> = Vec::new();

        if let Some(ref title) = payload.title {
            if *title != fm.title {
                changes.push("title");
            }
            fm.title = title.clone();
        }
        if let Some(ref tags) = payload.tags {
            if *tags != fm.tags {
                changes.push("tags");
            }
            fm.tags = tags.clone();
        }
        if let Some(ref summary) = payload.summary {
            if fm.summary.as_deref() != Some(summary) {
                changes.push("summary");
            }
            fm.summary = Some(summary.clone());
        }
        if let Some(ref byline) = payload.byline {
            let value = normalize_byline(Some(byline))?;
            if value != fm.byline {
                changes.push("byline");
            }
            fm.byline = value;
        }
        if let Some(draft) = payload.draft {
            if draft != fm.draft {
                if draft {
                    changes.push("unpublish")
                } else {
                    changes.push("publish")
                };
            }
            fm.draft = draft;
        }
        if let Some(ref new_body) = payload.body {
            if *new_body != body {
                changes.push("body");
            }
            body = new_body.clone();
        }
        if let Some(ref date) = payload.date {
            if *date != fm.date {
                validate_publication_date(date)?;
                changes.push("date");
            }
            fm.date = date.clone();
        }
        if let Some(ref publish_at) = payload.publish_at {
            let new_val = if publish_at.is_empty() {
                None
            } else {
                Some(publish_at.clone())
            };
            if new_val != fm.publish_at {
                if new_val.is_some() {
                    changes.push("schedule")
                } else {
                    changes.push("unschedule")
                };
            }
            fm.publish_at = new_val;
        }
        if let Some(ref requested) = payload.visibility {
            let visibility = parse_requested_visibility(requested)?;
            if visibility != fm.visibility {
                changes.push("visibility");
            }
            fm.visibility = visibility;
        }
        if let Some(sticky) = payload.sticky {
            if sticky != fm.sticky {
                if sticky {
                    changes.push("pin")
                } else {
                    changes.push("unpin")
                };
            }
            fm.sticky = sticky;
        }
        let mut parent_changed = false;
        if let Some(ref parent_category) = payload.parent_category {
            let new_val = if parent_category.is_empty() {
                None
            } else {
                Some(parent_category.clone())
            };
            if new_val != fm.parent_category {
                parent_changed = true;
            }
            fm.parent_category = new_val;
        }
        if let Some(ref parent_slug) = payload.parent_slug {
            let new_val = if parent_slug.is_empty() {
                None
            } else {
                Some(parent_slug.clone())
            };
            if new_val != fm.parent_slug {
                parent_changed = true;
            }
            fm.parent_slug = new_val;
        }
        if parent_changed {
            changes.push("parent");
        }

        // Compute the would-be new slug BEFORE validating parent assignment, so
        // that `validate_parent_assignment` compares the would-be final identity.
        // Without this hoist, a request that renames `foo → bar` AND sets the
        // parent to `bar` in the same payload would slip past the self-reference
        // check (the check would compare new parent `bar` against the OLD slug
        // `foo`).  The computation itself is pure — `slug::slugify` + a length /
        // charset check — so moving it up has no FS or DB side effects.  The
        // actual filesystem + DB rename still happens after content serialization
        // below.
        let new_slug = if let Some(ref req) = payload.slug {
            let s = slug::slugify(req);
            if s.is_empty() {
                return Err(ApiError::bad_request(
                    "Slug resolves to empty after sanitization",
                ));
            }
            validate_slug(&s)?;
            s
        } else {
            slug.clone()
        };

        // Validate the new parent assignment when it changed.  Uses the same
        // helper as `create` — self-reference / parent-exists / cycle / mixed.
        //
        // Cycle detection IS meaningful here (unlike create where the new post
        // has no DB row yet): the post being updated already has an existing row,
        // so walk_ancestors CAN find it if the new parent's chain reaches back.
        //
        // Pass `&new_slug` (not `&slug`) so the self-reference check sees the
        // would-be final slug — this catches "rename foo → bar AND set parent to
        // bar" as self-reference.
        if parent_changed {
            validate_parent_assignment(
                &state,
                &space,
                &category,
                &new_slug,
                fm.parent_category.as_deref(),
                fm.parent_slug.as_deref(),
            )
            .await?;
        }
        if let Some(ref license) = payload.license {
            let new_val = if license.is_empty() {
                None
            } else {
                Some(license.clone())
            };
            if new_val != fm.license {
                changes.push("license");
            }
            fm.license = new_val;
        }
        if let Some(ref cover) = payload.cover {
            let new_val = if cover.is_empty() {
                None
            } else {
                Some(cover.clone())
            };
            if new_val != fm.cover {
                changes.push("cover");
            }
            fm.cover = new_val;
        }

        // Publishing clears stale publish_at — but not if a new schedule was
        // explicitly set in the same request (draft → scheduled transition).
        if payload.draft == Some(false)
            && !fm.draft
            && fm.publish_at.is_some()
            && changes.contains(&"publish")
            && !changes.contains(&"schedule")
        {
            fm.publish_at = None;
        }
        let loses_public_readability = was_publicly_readable
            && (fm.draft
                || !fm.visibility.is_readable_without_grant()
                || sakka_content::content::graph::is_future_publish_at(&fm));

        // Use proper TOML serialization (prevents injection)
        let codename = sakka_db::spaces::get(&state.pool, &space)
            .await?
            .and_then(|row| row.git_remote);
        let head_before =
            crate::api::posts::mirror_head::before(&state.project_dir, codename.as_deref()).await;
        let content = serialize_post(&fm, &body)?;

        // Slug rename — `new_slug` was computed above (hoisted to support the
        // parent-validation self-reference check).
        let cat_dir = state
            .project_dir
            .join("content")
            .join(&space)
            .join(&category);

        let mut tx = crate::api::begin_content_write(
            &state.pool,
            &headers,
            state.is_https,
            &auth_user,
            &space,
            Some((&category, &slug)),
        )
        .await?;
        if new_slug != slug {
            let new_path = cat_dir.join(format!("{new_slug}.typ"));
            if new_path.exists() {
                return Err(ApiError::conflict("A post already occupies that URL"));
            }
            sakka_db::posts::relocate_in(
                &mut tx,
                &space,
                &category,
                &slug,
                &sakka_db::posts::row_from_fm(&space, &category, &new_slug, &fm, &path, author_id),
            )
            .await?;
            // The new source and the old one's removal stay one step, so a dropped
            // request cannot leave both files behind.
            let mtime = tokio::task::spawn_blocking({
                let (path, new_path, content) = (path.clone(), new_path.clone(), content.clone());
                move || {
                    write_new_source(&new_path, content.as_bytes())?;
                    if let Err(error) = std::fs::remove_file(&path) {
                        std::fs::remove_file(&new_path).map_err(|undo| {
                            ApiError::internal_logged("Could not rename the post. The changes may be incomplete. Check the server log for details.", format!(
                                "Rename failed: {error}; cleanup failed: {undo}"
                            ))
                        })?;
                        return Err(error.into());
                    }
                    Ok::<_, ApiError>(sakka_db::posts::file_mtime_ms(&new_path))
                }
            })
            .await??;
            let committed = async {
                sakka_db::posts::update_file_mtime_in(&mut tx, &space, &category, &new_slug, mtime?)
                    .await?;
                if loses_public_readability {
                    sakka_db::build_revision::mark_privacy_change_in(&mut tx).await?;
                }
                tx.commit().await?;
                Ok::<_, anyhow::Error>(())
            }
            .await;
            if let Err(error) = committed {
                let failure = error.to_string();
                tokio::task::spawn_blocking({
                    let (path, new_path, raw) = (path.clone(), new_path.clone(), raw.clone());
                    move || {
                        write_new_source(&path, raw.as_bytes()).map_err(|undo| {
                            ApiError::internal_logged("Could not rename the post. The changes may be incomplete. Check the server log for details.", format!(
                                "Rename commit failed: {failure}; source restoration failed: {undo:?}"
                            ))
                        })?;
                        std::fs::remove_file(&new_path).map_err(|undo| {
                            ApiError::internal_logged("Could not rename the post. The changes may be incomplete. Check the server log for details.", format!(
                                "Rename commit failed: {failure}; cleanup failed: {undo}"
                            ))
                        })
                    }
                })
                .await??;
                return Err(error.into());
            }
            changes.push("slug");
        } else {
            sakka_db::posts::upsert_in(
                &mut tx,
                &sakka_db::posts::row_from_fm(&space, &category, &slug, &fm, &path, author_id),
            )
            .await?;
            let mtime = tokio::task::spawn_blocking({
                let (path, content, raw) = (path.clone(), content.clone(), raw.clone());
                move || {
                    if let Err(error) = std::fs::write(&path, &content) {
                        std::fs::write(&path, &raw).map_err(|undo| {
                            ApiError::internal_logged("Could not save the post. The changes may be incomplete. Check the server log for details.", format!(
                                "Save failed: {error}; source restoration failed: {undo}"
                            ))
                        })?;
                        return Err(error.into());
                    }
                    Ok::<_, ApiError>(sakka_db::posts::file_mtime_ms(&path))
                }
            })
            .await??;
            let committed = async {
                sakka_db::posts::update_file_mtime_in(&mut tx, &space, &category, &slug, mtime?)
                    .await?;
                if loses_public_readability {
                    sakka_db::build_revision::mark_privacy_change_in(&mut tx).await?;
                }
                tx.commit().await?;
                Ok::<_, anyhow::Error>(())
            }
            .await;
            if let Err(error) = committed {
                tokio::fs::write(&path, &raw).await.map_err(|undo| {
                    ApiError::internal_logged("Could not save the post. The changes may be incomplete. Check the server log for details.", format!(
                        "Save commit failed: {error}; source restoration failed: {undo}"
                    ))
                })?;
                return Err(error.into());
            }
        }

        // Record this user as a contributor for the updated post.
        // Use new_slug (post-rename) so the contributor row tracks where
        // the post lives now, not where it lived before.
        if auth_user.id != 0 {
            let host = state.instance_host.as_deref().unwrap_or("");
            let identity = crate::api::local_identity(&auth_user.username, host);
            if let Err(e) = sakka_db::post_contributors::record_edit(
                &state.pool,
                &space,
                &category,
                &new_slug,
                &identity,
                Some(auth_user.id),
                Some(&auth_user.username),
                chrono::Utc::now().timestamp(),
            )
            .await
            {
                eprintln!("post_contributors write failed (update): {}", e);
            }
        }

        let is_publishing = changes.contains(&"publish");

        // Publishing a draft revokes its per-user shares: the post is no longer
        // author-only, so the explicit read grants are obsolete (and would
        // otherwise silently linger if the post were later unpublished).
        if is_publishing
            && let Err(e) =
                sakka_db::post_shares::remove_all_for_post(&state.pool, &space, &category, &new_slug)
                    .await
        {
            eprintln!("post_shares revoke-on-publish failed: {}", e);
        }

        let audit_action = if is_publishing {
            sakka_db::audit::actions::POST_PUBLISH
        } else {
            sakka_db::audit::actions::POST_UPDATE
        };
        let audit_id = format!("{}/{}/{}", space, category, new_slug);
        let _ = sakka_db::audit::log(
            &state.pool,
            Some(auth_user.id).filter(|&id| id != 0),
            audit_action,
            Some("post"),
            Some(&audit_id),
            None,
            None,
        )
        .await;

        // Helper: append user note as commit body if present
        let append_note = |subject: String| -> String {
            match &payload.note {
                Some(n) if !n.trim().is_empty() => format!("{}\n\n{}", subject, n.trim()),
                _ => subject,
            }
        };

        {
            let rel_path = format!("content/{}/{}/{}.typ", space, category, new_slug);
            let msg = if is_publishing {
                append_note(format!("Publish {}", new_slug))
            } else {
                let subject = if changes.is_empty() {
                    format!("Touch {}", new_slug)
                } else {
                    format!("Update {}: {}", new_slug, changes.join(", "))
                };
                append_note(subject)
            };
            crate::api::commit_for_space(&state, &space, vec![rel_path], msg).await;
        }

        // A legacy row has no trustworthy creation revision. Its first newly
        // committed edit becomes the lower history bound.
        if let Some(codename) = codename.as_deref()
            && let Some(author_id) = author_id
        {
            let repo_rel = format!("{space}/{category}/{new_slug}.typ");
            let project_dir = &state.project_dir;
            let before = head_before.as_ref();
            if let Some(head_after) =
                crate::api::posts::mirror_head::after(project_dir, codename, &repo_rel, before).await
            {
                sakka_db::posts::record_history_start(
                    &state.pool,
                    &space,
                    &category,
                    &new_slug,
                    &head_after,
                    author_id,
                )
                .await?;
            }
        }

        state.build_queue.build_background();

        // The file's effective path may have changed due to slug rename — recompute
        // before reading mtime so we always look at the current location.
        let final_path = cat_dir.join(format!("{}.typ", new_slug));
        let mut info = post_info(new_slug, &fm);
        info.modified = read_post_mtime(&final_path);
        Ok(Json(info))
    })
    .await
}

fn normalize_byline(value: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(value) = value.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    if value.chars().count() > 200 || value.chars().any(char::is_control) {
        return Err(ApiError::bad_request(
            "Byline must be at most 200 characters on one line",
        ));
    }
    Ok(Some(value.to_owned()))
}

/// Create only a new path; failed writes never replace an existing post.
/// Blocks on file I/O, so handlers call it inside spawn_blocking.
pub(crate) fn write_new_source(path: &std::path::Path, bytes: &[u8]) -> Result<(), ApiError> {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    let result = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    if let Err(error) = result {
        std::fs::remove_file(path).map_err(|undo| {
            ApiError::internal_logged("Could not save the post. The changes may be incomplete. Check the server log for details.", format!("Write failed: {error}; cleanup failed: {undo}"))
        })?;
        return Err(error.into());
    }
    Ok(())
}
