//! Validated space-setting values and theme checks before an authorized write.

use super::{ApiError, AppState, ValidatedEntry};

pub(super) async fn check_space_theme(
    state: &AppState,
    entries: &[ValidatedEntry],
) -> Result<(), ApiError> {
    if let Some(theme) = entries
        .iter()
        .find(|entry| entry.def.key == "theme")
        .and_then(|entry| entry.value.as_deref())
        .filter(|theme| !theme.is_empty())
    {
        crate::api::theme_assignments_handler::require_theme(&state.project_dir, theme).await?;
    }
    Ok(())
}

pub(super) fn apply_space_fields(
    row: &mut sakka_db::spaces::SpaceRow,
    entries: &[ValidatedEntry],
) -> Result<sakka_db::spaces::authorized_write::ThemeChange, ApiError> {
    use sakka_db::spaces::authorized_write::ThemeChange;
    let mut theme = ThemeChange::Unchanged;
    for entry in entries {
        let value = &entry.value;
        match entry.def.key {
            "theme" => {
                theme = match value.as_deref() {
                    Some(value) if !value.is_empty() => ThemeChange::Set(value.to_owned()),
                    _ => ThemeChange::Clear,
                };
            }
            // `name`/`visibility` are non-`Option` `String` columns (`NOT
            // NULL` in the schema), so they're plain-assigned rather than
            // wrapped in `Some`. Both are `Required` in the manifest, so
            // `validate_patch` never lets `value` be `None` for either —
            // the `ok_or_else` below is a defensive backstop (belt and
            // suspenders), not the primary gate: it only fires if a `None`
            // ever reaches `apply_space` by some path other than
            // `validate_patch`.
            "name" => {
                row.name = value
                    .clone()
                    .ok_or_else(|| ApiError::bad_request("'name': null is not allowed"))?
            }
            "visibility" => {
                row.visibility = value
                    .as_deref()
                    .ok_or_else(|| ApiError::bad_request("'visibility': null is not allowed"))?
                    .parse()
                    .map_err(ApiError::bad_request)?;
            }
            "description" => row.description = value.clone(),
            "default_visibility" => row.default_visibility = value.clone(),
            "default_license" => row.default_license = value.clone(),
            "layout" => row.layout = value.clone(),
            "sections" => row.sections_json = value.clone(),
            "cover" => row.cover = value.clone(),
            "cover_remix_id" => {
                row.cover_remix_id = match value {
                    Some(v) => {
                        let rid = v.parse::<i64>().map_err(|_| {
                            ApiError::bad_request("'cover_remix_id': not a valid integer")
                        })?;
                        // 0-or-negative = clear, matching the legacy wire contract
                        // (`spaces.rs`'s `update_settings`: `rid <= 0 => None`).
                        if rid <= 0 { None } else { Some(rid) }
                    }
                    None => None,
                }
            }
            "cover_video" => row.cover_video = value.clone(),
            "card_label" => row.card_label = value.clone(),
            "accent_color" => row.accent_color = value.clone(),
            "card_source" => row.card_source = value.clone(),
            "card_animation" => row.card_animation = value.clone(),
            // Unreachable: `stores_match_scopes` plus the manifest's fixed
            // 15-key Space-scope list mean every possible `def.key` reaching
            // this loop is one of the arms above.
            _ => {}
        }
    }

    Ok(theme)
}
