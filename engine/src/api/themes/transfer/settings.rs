//! The theme settings file inside an exported theme archive.
//!
//! A theme's files live in its folder, but its edits live in the database
//! (`theme_configs`): token overrides, structure, background, decoration and
//! component settings, per scope. Export writes the theme-wide ones to
//! [`SETTINGS_FILE`] at the archive root and import writes them back, so a
//! theme moves between instances with its edits.
//!
//! Only theme-wide rows travel ([`is_theme_wide`]). Homepage and per-space rows
//! are this instance's data: they name its spaces, would attach to an
//! unrelated space with the same slug elsewhere, and their backdrops and
//! decorations point at media the archive doesn't carry. Duplicate, on the same
//! instance, copies those rows too.
//!
//! The file is an addition to the archive, not a format change: an importer
//! without this module installs the file into the theme folder, where nothing
//! reads it, and imports the rest as before. An archive without the file
//! imports with no settings, as before.
//!
//! The values are installed as stored, the same as the package's templates and
//! scripts: import is the trusted tier (see [`super`]). The file's shape is
//! still checked strictly and a malformed file rejects the whole import.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use sakka_db::theme_configs::ThemeConfigRow;

/// Name of the settings file at the archive root.
pub(super) const SETTINGS_FILE: &str = "theme-settings.json";

/// The only file version this module writes and reads.
const VERSION: u32 = 1;

/// Most settings a file may carry. A theme has a handful per scope; this only
/// bounds the database writes of one import.
const MAX_SETTINGS: usize = 1000;

/// Longest scope or key name accepted.
const MAX_NAME_LEN: usize = 128;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingsFile {
    version: u32,
    settings: Vec<Setting>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Setting {
    scope: String,
    key: String,
    config: Value,
}

/// The settings file for `rows`, as pretty-printed JSON.
pub(super) fn to_file(rows: &[ThemeConfigRow]) -> anyhow::Result<Vec<u8>> {
    let file = SettingsFile {
        version: VERSION,
        settings: rows
            .iter()
            .map(|(scope, key, config)| Setting {
                scope: scope.clone(),
                key: key.clone(),
                config: config.clone(),
            })
            .collect(),
    };
    Ok(serde_json::to_vec_pretty(&file)?)
}

/// Parse a settings file. Returns why it was rejected.
pub(super) fn from_file(bytes: &[u8]) -> Result<Vec<ThemeConfigRow>, String> {
    let file: SettingsFile =
        serde_json::from_slice(bytes).map_err(|e| format!("Invalid {SETTINGS_FILE}: {e}"))?;
    if file.version != VERSION {
        return Err(format!(
            "Unsupported {SETTINGS_FILE} version {} (expected {VERSION})",
            file.version
        ));
    }
    if file.settings.len() > MAX_SETTINGS {
        return Err(format!(
            "{SETTINGS_FILE} has too many settings ({} > {MAX_SETTINGS})",
            file.settings.len()
        ));
    }
    let mut seen = std::collections::HashSet::new();
    let mut rows = Vec::with_capacity(file.settings.len());
    for setting in file.settings {
        for name in [&setting.scope, &setting.key] {
            if !is_valid_name(name) {
                return Err(format!("{SETTINGS_FILE} has an invalid name: '{name}'"));
            }
        }
        if !is_theme_wide(&setting.scope) {
            return Err(format!(
                "{SETTINGS_FILE} has settings for '{}'; only theme-wide settings can be imported",
                setting.scope
            ));
        }
        if !seen.insert((setting.scope.clone(), setting.key.clone())) {
            return Err(format!(
                "{SETTINGS_FILE} sets '{}' '{}' twice",
                setting.scope, setting.key
            ));
        }
        rows.push((setting.scope, setting.key, setting.config));
    }
    Ok(rows)
}

/// Whether a stored row belongs to the theme itself rather than to where this
/// instance uses it: the site-wide `default` scope, component settings, and
/// the `style` rows (the login card style).
pub(super) fn is_theme_wide(scope: &str) -> bool {
    matches!(scope, "default" | "component" | "style")
}

/// Scope and key names as the server writes them: `default`, `space.<slug>`,
/// `component`, `tokens_dark` and the like.
fn is_valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME_LEN
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(scope: &str, key: &str, config: Value) -> ThemeConfigRow {
        (scope.to_string(), key.to_string(), config)
    }

    #[test]
    fn a_settings_file_round_trips() {
        let rows = vec![
            row(
                "component",
                "cards",
                serde_json::json!({"depth": "elevated"}),
            ),
            row(
                "default",
                "tokens",
                serde_json::json!({"color.accent": "#0f766e"}),
            ),
            row(
                "style",
                "bg_effects",
                serde_json::json!({"_cardStyle": "glass"}),
            ),
        ];
        assert_eq!(from_file(&to_file(&rows).unwrap()).unwrap(), rows);
    }

    #[test]
    fn malformed_files_are_rejected() {
        let rejected = |json: &str| from_file(json.as_bytes()).unwrap_err();
        rejected("not json");
        rejected(r#"{"settings": []}"#);
        rejected(r#"{"version": 2, "settings": []}"#);
        rejected(r#"{"version": 1, "settings": [], "extra": 1}"#);
        rejected(r#"{"version": 1, "settings": [{"scope": "", "key": "tokens", "config": {}}]}"#);
        rejected(
            r#"{"version": 1, "settings": [{"scope": "default", "key": "a/b", "config": {}}]}"#,
        );
        rejected(
            r#"{"version": 1, "settings": [
                {"scope": "default", "key": "tokens", "config": {}},
                {"scope": "default", "key": "tokens", "config": {}}
            ]}"#,
        );
    }

    #[test]
    fn a_file_with_too_many_settings_is_rejected() {
        let rows: Vec<ThemeConfigRow> = (0..=MAX_SETTINGS)
            .map(|i| row("component", &format!("c{i}"), Value::Null))
            .collect();
        assert!(from_file(&to_file(&rows).unwrap()).is_err());
    }
}
