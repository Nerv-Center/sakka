//! Authenticated post creation and editing, including parent validation and indexing.
use crate::api::posts::*;
use sakka_content::content::post_visibility::PostVisibility;
use sakka_content::content::source_envelope::SourceEnvelope;
use sakka_db::post_schedules::{forget_refusal_in, refused_schedule_at, set_scheduled_by_in};

fn validate_publication_date(value: &str) -> Result<(), ApiError> {
    if sakka_content::publication_date::parse(value).is_none() {
        return Err(ApiError::bad_request(
            "Publication date must be YYYY-MM-DD or an ISO timestamp with a timezone",
        ));
    }
    Ok(())
}

/// The publication time a request sets: none for an empty value, else a time
/// the content parser accepts. Text it refuses would hide the post until fixed.
fn requested_publish_at(value: &str) -> Result<Option<String>, ApiError> {
    if sakka_content::content::publish_at::is_invalid(value) {
        return Err(ApiError::bad_request(
            sakka_content::content::publish_at::INVALID_PUBLISH_AT,
        ));
    }
    Ok(Some(value.to_owned()).filter(|value| !value.is_empty()))
}

/// Whether `publish_at` is a readable time that has not passed.
pub(super) fn still_to_come(publish_at: Option<&str>) -> bool {
    publish_at.is_some_and(|at| {
        !sakka_content::content::publish_at::is_invalid(at)
            && sakka_content::content::publish_at::hidden_by_publish_at(Some(at))
    })
}

/// Whether the change from `previous`, or a new post, makes the time of `next`
/// count: it gives a post that is no draft that time, or turns the draft off
/// while the time is still to come.
pub(crate) fn sets_time(previous: Option<&Frontmatter>, next: &Frontmatter) -> bool {
    let time = next.publish_at.as_deref().filter(|at| !at.is_empty());
    if next.draft || time.is_none() {
        return false;
    }
    previous.is_none_or(|previous| {
        previous.publish_at.as_deref() != time || previous.draft && still_to_come(time)
    })
}

/// Whether the request schedules the post for the time it names.
fn requests_schedule(payload: &UpdatePost) -> Result<bool, ApiError> {
    if payload.reschedule != Some(true) {
        return Ok(false);
    }
    let time = payload.publish_at.as_deref().filter(|at| !at.is_empty());
    let Some(time) = time else {
        return Err(ApiError::bad_request("Choose a publish time."));
    };
    // The post would be public at once, which only publishing it may do.
    if !sakka_content::content::publish_at::hidden_by_publish_at(Some(time)) {
        return Err(ApiError::bad_request("The publish time has passed."));
    }
    if payload.draft == Some(true) {
        return Err(ApiError::bad_request("A draft cannot be scheduled."));
    }
    Ok(true)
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
    crate::api::mutation::run(state.clone(), move |operation| async move {
        require_content_creator(&auth_user)?;
        // A new post in a space or category the build leaves out would be
        // left out too.
        crate::api::validate_new_address_part("Space", &space)?;
        crate::api::validate_new_address_part("Category", &category)?;
        require_space_write(&state.pool, &auth_user, &space).await?;
        crate::api::access::require_cover_allowed(
            &state,
            &auth_user,
            &space,
            None,
            payload.cover.as_deref(),
        )
        .await?;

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
            // A typed slug is checked as typed; one made from the title is
            // cut to fit.
            _ => sakka_content::identifier::slug_from_name(&payload.title),
        };
        validate_new_slug(&slug)?;
        managed::require_free_address(&state, &space, &category, &slug).await?;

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
            .unwrap_or_else(sakka_content::dates::local_today);
        validate_publication_date(&today)?;
        let publish_at = match payload.publish_at.as_deref() {
            Some(value) => requested_publish_at(value)?,
            None => None,
        };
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
            publish_at,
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
        operation
            .enlist(sakka_db::filesystem_mutations::record(&mut tx, operation.id()).await?)
            .await?;
        operation.create_file(&path, content.as_bytes()).await?;
        sakka_db::posts::upsert_in(
            &mut tx,
            &sakka_db::posts::row_from_fm(&space, &category, &slug, &fm, &path, author_id),
        )
        .await?;
        if sets_time(None, &fm) {
            let location = sakka_db::post_documents::PostLocation {
                space: space.clone(),
                category: category.clone(),
                slug: slug.clone(),
            };
            set_scheduled_by_in(&mut tx, &location, auth_user.account_id()).await?;
        }
        sakka_db::audit::log_in(
            &mut tx,
            auth_user.account_id(),
            sakka_db::audit::actions::POST_CREATE,
            Some("post"),
            Some(&format!("{space}/{category}/{slug}")),
            None,
            None,
        )
        .await?;
        operation.finish(tx.commit().await).await?;

        record_contributor(&state, &auth_user, &space, &category, &slug).await;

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
                crate::api::posts::mirror_head::after(project_dir, codename, &repo_rel, before)
                    .await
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
        let _sources =
            crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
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
    crate::api::mutation::run(state.clone(), move |operation| async move {
        validate_slug(&space)?;
        validate_slug(&category)?;
        validate_slug(&slug)?;
        let reschedules = requests_schedule(&payload)?;
        let record =
            match managed::require_legacy_write(&state, &auth_user, &space, &category, &slug)
                .await?
            {
                managed::LegacyTarget::File => None,
                managed::LegacyTarget::Record { .. } if reschedules => {
                    return Err(super::record_edits::open_in_editor());
                }
                managed::LegacyTarget::Record {
                    document,
                    live: false,
                } => {
                    return super::record_edits::save_draft(
                        &state, &auth_user, &headers, *document, &payload,
                    )
                    .await;
                }
                managed::LegacyTarget::Record {
                    document,
                    live: true,
                } => Some(document),
            };

        let author_id =
            sakka_db::posts::find_author_id(&state.pool, &space, &category, &slug).await?;
        // No other edit runs beside this one, so what they may open now holds until
        // the edit is stored. The post may have changed while this one waited.
        let access = if author_id == Some(auth_user.id) {
            None
        } else {
            crate::api::access::require_post_in_view(
                &state,
                &auth_user,
                &space,
                &category,
                &slug,
                crate::api::access::Purpose::Edit,
            )
            .await?
        };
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
        let envelope = if record.is_some() {
            Some(
                SourceEnvelope::parse(raw.clone())
                    .map_err(sakka_db::post_documents::DocumentError::from)
                    .map_err(managed::record_write_error)?,
            )
        } else {
            None
        };
        let (mut fm, mut body) = match &envelope {
            Some(envelope) => (
                envelope
                    .frontmatter()
                    .map_err(sakka_db::post_documents::DocumentError::from)
                    .map_err(managed::record_write_error)?,
                envelope.body().to_owned(),
            ),
            None => parse_frontmatter(&raw)?,
        };
        if access == Some(crate::api::access::PostAccess::Blocked)
            && (requested_slug(&payload, &slug)? != slug || changes_other_fields(&fm, &payload)?)
        {
            return Err(ApiError::forbidden("Post author access required"));
        }
        crate::api::access::require_cover_allowed(
            &state,
            &auth_user,
            &space,
            None,
            payload
                .cover
                .as_deref()
                .filter(|cover| Some(*cover) != fm.cover.as_deref()),
        )
        .await?;
        if fm.draft
            && let Some(document) = &record
        {
            super::record_edits::refuse_schedule_change(document, &payload)?;
        }
        let previous = fm.clone();
        let mut changes = apply_update(&mut fm, &mut body, &payload)?;
        if reschedules && fm.draft {
            return Err(ApiError::bad_request("A draft cannot be scheduled."));
        }
        let location = sakka_db::post_documents::PostLocation {
            space: space.clone(),
            category: category.clone(),
            slug: slug.clone(),
        };
        // A blocked post that was made a draft in its file keeps its time and
        // stays blocked when the draft is turned off before that time.
        if payload.publish_at.is_none()
            && changes.contains(&"publish")
            && still_to_come(previous.publish_at.as_deref())
            && refused_schedule_at(&state.pool, &location)
                .await?
                .refuses(&location, previous.publish_at.as_deref())
        {
            fm.publish_at.clone_from(&previous.publish_at);
        }
        let new_slug = requested_slug(&payload, &slug)?;
        // The site build leaves out a post whose address breaks the identifier
        // rule, so publishing it would report success for a page never built.
        if changes.contains(&"publish") {
            sakka_content::identifier::check_address(&space, &category, &new_slug).map_err(
                |error| {
                    ApiError::bad_request(format!(
                        "{error}. Move the post to a new address before publishing."
                    ))
                },
            )?;
        }
        if record.is_some() && new_slug != slug {
            return Err(ApiError::conflict(
                "Managed post requires the document editor",
            ));
        }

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
        if changes.contains(&"parent") {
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
        // Use proper TOML serialization (prevents injection)
        let codename = sakka_db::spaces::get(&state.pool, &space)
            .await?
            .and_then(|row| row.git_remote);
        let head_before =
            crate::api::posts::mirror_head::before(&state.project_dir, codename.as_deref()).await;
        let content = match &envelope {
            Some(envelope) => super::record_edits::record_source(envelope, &fm, &body)?
                .raw()
                .to_owned(),
            None => serialize_post(&fm, &body)?,
        };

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
        operation
            .enlist(sakka_db::filesystem_mutations::record(&mut tx, operation.id()).await?)
            .await?;
        let loses_public_readability = record.is_none()
            && !sakka_db::publications::posts::publicly_readable(&fm)
            && sakka_db::publications::posts::released_in(&mut tx, &location, &previous)
                .await
                .map_err(managed::record_write_error)?;
        let was_refused = refused_schedule_at(&mut *tx, &location)
            .await?
            .refuses(&location, previous.publish_at.as_deref());
        let final_path = if new_slug != slug {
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
            operation.move_path(&path, &new_path).await?;
            changes.push("slug");
            new_path
        } else if record.is_some() {
            managed::record_request_edit_in(&mut tx, &location, &content, &auth_user).await?;
            path.clone()
        } else {
            sakka_db::posts::upsert_in(
                &mut tx,
                &sakka_db::posts::row_from_fm(&space, &category, &slug, &fm, &path, author_id),
            )
            .await?;
            path.clone()
        };
        operation.write(&final_path, content.as_bytes()).await?;
        sakka_db::posts::update_file_mtime_in(
            &mut tx,
            &space,
            &category,
            &new_slug,
            sakka_db::posts::file_mtime_ms(&final_path)?,
        )
        .await?;
        if loses_public_readability {
            sakka_db::build_revision::mark_privacy_change_in(&mut tx).await?;
        }
        let saved_at = sakka_db::post_documents::PostLocation {
            slug: new_slug.clone(),
            ..location
        };
        // Without the block an administrator could not find the draft again.
        let drafts = changes.contains(&"unpublish")
            && access != Some(crate::api::access::PostAccess::Blocked);
        if drafts || reschedules {
            forget_refusal_in(&mut tx, &saved_at).await?;
        }
        if reschedules || sets_time(Some(&previous), &fm) {
            set_scheduled_by_in(&mut tx, &saved_at, auth_user.account_id()).await?;
        }
        // A blocked post is not public and never becomes so by itself, so the
        // edit that ends the block publishes it, as turning the draft off does.
        let is_publishing = !fm.draft
            && (previous.draft || was_refused)
            && !refused_schedule_at(&mut *tx, &saved_at)
                .await?
                .refuses(&saved_at, fm.publish_at.as_deref());
        if is_publishing {
            sakka_db::post_shares::remove_all_for_post_in(&mut tx, &space, &category, &new_slug)
                .await?;
        }
        let audit_action = if is_publishing {
            sakka_db::audit::actions::POST_PUBLISH
        } else {
            sakka_db::audit::actions::POST_UPDATE
        };
        // Use new_slug (post-rename) so the row names where the post lives
        // now, not where it lived before.
        sakka_db::audit::log_in(
            &mut tx,
            auth_user.account_id(),
            audit_action,
            Some("post"),
            Some(&format!("{space}/{category}/{new_slug}")),
            None,
            None,
        )
        .await?;
        operation.finish(tx.commit().await).await?;

        record_contributor(&state, &auth_user, &space, &category, &new_slug).await;

        // Helper: append user note as commit body if present
        let append_note = |subject: String| -> String {
            match &payload.note {
                Some(n) if !n.trim().is_empty() => format!("{}\n\n{}", subject, n.trim()),
                _ => subject,
            }
        };

        {
            let rel_path = format!("content/{}/{}/{}.typ", space, category, new_slug);
            let msg = append_note(edit_subject(&new_slug, is_publishing, &changes));
            crate::api::commit_for_space(&state, &space, vec![rel_path], msg).await;
        }

        // A legacy row has no trustworthy creation revision. Its first newly
        // committed edit becomes the lower history bound.
        if record.is_none()
            && let Some(codename) = codename.as_deref()
            && let Some(author_id) = author_id
        {
            let repo_rel = format!("{space}/{category}/{new_slug}.typ");
            let project_dir = &state.project_dir;
            let before = head_before.as_ref();
            if let Some(head_after) =
                crate::api::posts::mirror_head::after(project_dir, codename, &repo_rel, before)
                    .await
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
        let _sources =
            crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
        info.modified = read_post_mtime(&final_path);
        Ok(Json(info))
    })
    .await
}

/// The first line of the git commit of an edit. A draft turned off without
/// publishing the post is a change of its `draft` field.
fn edit_subject(slug: &str, publishes: bool, changes: &[&str]) -> String {
    if publishes {
        return format!("Publish {slug}");
    }
    if changes.is_empty() {
        return format!("Touch {slug}");
    }
    let changes: Vec<_> = changes
        .iter()
        .map(|change| {
            if *change == "publish" {
                "draft"
            } else {
                *change
            }
        })
        .collect();
    format!("Update {slug}: {}", changes.join(", "))
}

pub(crate) async fn record_contributor(
    state: &AppState,
    user: &AuthUser,
    space: &str,
    category: &str,
    slug: &str,
) {
    if user.id != 0 {
        let identity = crate::api::local_identity(
            &user.username,
            state.instance_host.as_deref().unwrap_or(""),
        );
        if let Err(error) = sakka_db::post_contributors::record_edit(
            &state.pool,
            space,
            category,
            slug,
            &identity,
            Some(user.id),
            Some(&user.username),
            sakka_content::dates::now_seconds(),
        )
        .await
        {
            tracing::warn!(%error, space, category, slug, "post contributor write failed");
        }
    }
}

pub(super) fn apply_update(
    fm: &mut Frontmatter,
    body: &mut String,
    payload: &UpdatePost,
) -> Result<Vec<&'static str>, ApiError> {
    let mut changes: Vec<&'static str> = Vec::new();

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
                changes.push("unpublish");
            } else {
                changes.push("publish");
            };
        }
        fm.draft = draft;
    }
    if let Some(ref new_body) = payload.body {
        if *new_body != *body {
            changes.push("body");
        }
        *body = new_body.clone();
    }
    if let Some(ref date) = payload.date {
        if *date != fm.date {
            validate_publication_date(date)?;
            changes.push("date");
        }
        fm.date = date.clone();
    }
    if let Some(ref publish_at) = payload.publish_at {
        let new_val = Some(publish_at.clone()).filter(|value| !value.is_empty());
        // Unchanged text is not checked, so a post that already stores text
        // that is not a time can still be edited in its other fields.
        if new_val != fm.publish_at {
            requested_publish_at(publish_at)?;
            if new_val.is_some() {
                changes.push("schedule");
            } else {
                changes.push("unschedule");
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
                changes.push("pin");
            } else {
                changes.push("unpin");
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

    // Publishing clears a stale time, but not one the request schedules the
    // draft for: a new one, or the stored one while it is still to come.
    let schedules = changes.contains(&"schedule")
        || payload.publish_at.is_some() && still_to_come(fm.publish_at.as_deref());
    if changes.contains(&"publish") && !schedules {
        fm.publish_at = None;
    }
    Ok(changes)
}

/// Whether `payload` changes more of the post than its text, title, publication
/// time and draft state. These are what an administrator may change while the
/// schedule of the post is blocked; the editor sends all fields with each save.
fn changes_other_fields(stored: &Frontmatter, payload: &UpdatePost) -> Result<bool, ApiError> {
    let mut requested = stored.clone();
    apply_update(&mut requested, &mut String::new(), payload)?;
    Ok(other_fields(stored)? != other_fields(&requested)?)
}

/// The fields of a post but its title, publication time and draft state. An
/// empty text field is the same as none.
fn other_fields(fm: &Frontmatter) -> Result<String, ApiError> {
    let mut fm = fm.clone();
    fm.title.clear();
    fm.publish_at = None;
    fm.draft = false;
    for field in [
        &mut fm.summary,
        &mut fm.byline,
        &mut fm.parent_category,
        &mut fm.parent_slug,
        &mut fm.license,
        &mut fm.cover,
    ] {
        *field = field
            .take()
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty());
    }
    Ok(serialize_post(&fm, "")?)
}

/// The slug an update leaves the post at. Only a changed slug must pass the
/// site build's identifier rule, so a post stored before that rule can still
/// be edited without renaming it.
pub(super) fn requested_slug(payload: &UpdatePost, current: &str) -> Result<String, ApiError> {
    Ok(if let Some(ref req) = payload.slug {
        let s = slug::slugify(req);
        if s.is_empty() {
            return Err(ApiError::bad_request(
                "Slug resolves to empty after sanitization",
            ));
        }
        if s == current {
            validate_slug(&s)?;
        } else {
            validate_new_slug(&s)?;
        }
        s
    } else {
        current.to_owned()
    })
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

#[cfg(test)]
mod tests {
    use super::edit_subject;

    #[test]
    fn the_commit_of_an_edit_names_a_draft_turned_off_without_publishing() {
        for (publishes, changes, subject) in [
            (true, vec!["publish"], "Publish entry"),
            (true, vec!["schedule"], "Publish entry"),
            (false, vec!["publish"], "Update entry: draft"),
            (
                false,
                vec!["title", "publish"],
                "Update entry: title, draft",
            ),
            (false, vec!["unpublish"], "Update entry: unpublish"),
            (false, vec![], "Touch entry"),
        ] {
            assert_eq!(edit_subject("entry", publishes, &changes), subject);
        }
    }
}
