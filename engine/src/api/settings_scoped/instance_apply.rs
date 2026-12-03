//! Validated instance settings writes across KV and site TOML stores.

use super::*;

/// Instance scope: one `Kv` batch write plus an optional `Toml`
/// (`sakka.toml`) load/mutate/save — gated by the crawler cross-field rule
/// and the `site.custom_snippets` JS-filter transform, both of which need
/// `state` (a stored setting, a loaded `SiteConfig`) and so can't live in
/// the pure `validate_patch`. After the write, a saved crawler setting
/// reaches the crawler observer and the crawler cache at once. Store-level
/// tests only; requests use [`apply_instance_authorized`].
#[cfg(test)]
pub(super) async fn apply_instance(
    state: &AppState,
    entries: Vec<ValidatedEntry>,
) -> Result<(), ApiError> {
    let entries = prepare_instance(state, entries).await?;
    let effects = apply_instance_inner(state, entries, None, None).await?;
    effects.apply(state).await;
    Ok(())
}

/// Persist instance settings while the administrator's write guard is held.
/// The caller commits the guard before applying runtime refresh effects.
pub(super) async fn apply_instance_authorized(
    state: &AppState,
    entries: Vec<ValidatedEntry>,
    writer: &mut sakka_db::settings::admin_write::AdminWrite,
    operation: &crate::api::mutation::Operation,
) -> Result<InstanceEffects, ApiError> {
    apply_instance_inner(state, entries, Some(writer), Some(operation)).await
}

pub(super) struct InstanceEffects {
    refresh_observer: bool,
    refresh_crawler_cache: bool,
}

impl InstanceEffects {
    pub(super) async fn apply(self, state: &AppState) {
        if self.refresh_observer
            && let Err(error) = crate::serve::crawler_observer::refresh_config(state).await
        {
            tracing::warn!(%error, "saved observation settings; retaining last known runtime configuration until refresh succeeds");
        }
        if self.refresh_crawler_cache {
            state.reload_crawler_cache().await;
        }
    }
}

/// Validate and normalize instance entries before opening the authority write transaction.
pub(super) async fn prepare_instance(
    state: &AppState,
    mut entries: Vec<ValidatedEntry>,
) -> Result<Vec<ValidatedEntry>, ApiError> {
    check_crawler_cross_field(state, &entries).await?;
    check_theme_settings(state, &entries).await?;

    // `site.custom_snippets`: strip JS-typed snippets when custom JS isn't
    // allowed. Ports `settings.rs`'s `update_settings` JS-filtering
    // verbatim, so a patch through the new API produces the exact stored
    // result the legacy handler did.
    if let Some(entry) = entries
        .iter_mut()
        .find(|e| e.def.key == "site.custom_snippets")
    {
        let raw = entry.value.as_deref().expect(
            "site.custom_snippets is Instance-scope: validate_patch only emits None for Space",
        );
        let parsed: Vec<serde_json::Value> = serde_json::from_str(raw)
            .map_err(|e| ApiError::bad_request(format!("invalid snippets JSON: {e}")))?;
        let config = crate::site_config::load(&state.project_dir).await?;
        let filtered: Vec<&serde_json::Value> = if config.security.allow_custom_js {
            parsed.iter().collect()
        } else {
            parsed
                .iter()
                .filter(|s| s["type"].as_str() != Some("js"))
                .collect()
        };
        entry.value =
            Some(serde_json::to_string(&filtered).map_err(|e| {
                ApiError::bad_request(format!("failed to serialize snippets: {e}"))
            })?);
    }

    Ok(entries)
}

async fn apply_instance_inner(
    state: &AppState,
    entries: Vec<ValidatedEntry>,
    writer: Option<&mut sakka_db::settings::admin_write::AdminWrite>,
    operation: Option<&crate::api::mutation::Operation>,
) -> Result<InstanceEffects, ApiError> {
    let mut kv_entries: Vec<(&str, &str)> = Vec::new();
    let mut toml_entries: Vec<&ValidatedEntry> = Vec::new();
    for entry in &entries {
        match entry.def.store {
            Store::Kv => kv_entries.push((
                entry.def.key,
                entry
                    .value
                    .as_deref()
                    .expect("Instance-scope entries are never None — null-clears is Space-only"),
            )),
            Store::Toml => toml_entries.push(entry),
            // `settings_manifest::stores_match_scopes` guarantees an
            // Instance-scope entry is never SpaceColumn/UserPref-backed.
            Store::SpaceColumn | Store::UserPref => {}
        }
    }

    if !kv_entries.is_empty() {
        match writer {
            Some(writer) => {
                writer.set_batch(&kv_entries).await?;
            }
            None => {
                sakka_db::settings::set_batch(&state.pool, &kv_entries).await?;
            }
        }
    }

    if !toml_entries.is_empty() {
        let mut config = crate::site_config::load(&state.project_dir).await?;
        for entry in &toml_entries {
            let value = entry
                .value
                .as_deref()
                .expect("Instance-scope entries are never None — null-clears is Space-only");
            apply_toml_field(entry.def.key, value, &mut config);
        }
        if let Some(operation) = operation {
            crate::site_config::save_journaled(&config, &state.project_dir, operation).await?;
        } else {
            crate::site_config::save(&config, &state.project_dir).await?;
        }
    }

    Ok(InstanceEffects {
        refresh_observer: entries
            .iter()
            .any(|e| e.def.key.starts_with("crawler.observation_")),
        refresh_crawler_cache: entries
            .iter()
            .any(|e| CrawlerCache::SETTINGS.contains(&e.def.key)),
    })
}

async fn check_theme_settings(
    state: &AppState,
    entries: &[ValidatedEntry],
) -> Result<(), ApiError> {
    check_theme_values(
        &state.project_dir,
        &entries
            .iter()
            .map(|entry| (entry.def.key, entry.value.as_deref()))
            .collect::<Vec<_>>(),
    )
    .await
}

/// The site default and homepage theme settings must name a theme with a
/// folder under `themes/`: every build loads both, so a missing one would
/// fail each later build. An empty value means unset and is always allowed.
/// Other keys are ignored. Checks instance PATCHes and settings imports.
pub(crate) async fn check_theme_values(
    project_dir: &std::path::Path,
    values: &[(&str, Option<&str>)],
) -> Result<(), ApiError> {
    for &(key, value) in values {
        let theme = match (key, value) {
            (_, None | Some("")) => continue,
            ("site.default_theme", Some(value)) => {
                sakka_content::config::effective_default_theme(Some(value))
            }
            ("site.homepage_theme", Some(value)) => value,
            _ => continue,
        };
        if !crate::site_themes::theme_exists(&project_dir.join("themes"), theme).await {
            return Err(ApiError::bad_request(format!(
                "'{key}': Theme '{theme}' does not exist"
            )));
        }
    }
    Ok(())
}

/// Legacy `update_settings` silently dropped any `crawler.*` flag unless
/// `crawler_policy` was already `"custom"` — a control a settings UI could
/// toggle with no visible effect on save. The scoped API rejects such a
/// patch outright instead (a behavior change from the legacy endpoint): the
/// six custom enforcement flags require `crawler.policy == "custom"`, either
/// set in the same patch or already stored. Observation settings are
/// independent of the enforcement preset.
async fn check_crawler_cross_field(
    state: &AppState,
    entries: &[ValidatedEntry],
) -> Result<(), ApiError> {
    let has_other_flag = entries.iter().any(|e| {
        matches!(
            e.def.key,
            "crawler.seo_index"
                | "crawler.ai_robots"
                | "crawler.ai_403"
                | "crawler.ai_xrobots"
                | "crawler.honeypot"
                | "crawler.tarpit"
        )
    });
    if !has_other_flag {
        return Ok(());
    }
    let patch_sets_custom = entries
        .iter()
        .any(|e| e.def.key == "crawler.policy" && e.value.as_deref() == Some("custom"));
    if patch_sets_custom || sakka_db::settings::crawler_policy(&state.pool).await == "custom" {
        return Ok(());
    }
    Err(ApiError::bad_request(
        "Choose the Custom policy to change individual protections.",
    ))
}

/// Apply one `Store::Toml` entry's canonical string onto a loaded
/// `SiteConfig` — the write-side dual of `toml_field`. Ports the
/// `base_url`/`editor.tinymist_lsp` mutation out of `settings.rs`'s
/// `update_settings` verbatim.
///
/// `pub(crate)`: also reused by `settings::import_settings`'s v2 path to
/// apply the export's `infra` map through the same load/mutate/save
/// semantics the scoped PATCH engine uses.
pub(crate) fn apply_toml_field(key: &str, value: &str, config: &mut SiteConfig) {
    match key {
        "base_url" => config.base_url = value.to_string(),
        "editor.tinymist_lsp" => config.editor.tinymist_lsp = value == "true",
        _ => {}
    }
}
