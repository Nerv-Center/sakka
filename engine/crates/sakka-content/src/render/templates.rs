use std::collections::HashMap;
use std::path::Path;

use anyhow::{anyhow, Result};
use tera::{Context, Tera};

pub struct TemplateEngine {
    engines: HashMap<String, Tera>,
}

impl TemplateEngine {
    pub fn load(themes_dir: &Path, theme_names: &[&str]) -> Result<Self> {
        let mut engines = HashMap::new();

        for name in theme_names {
            let theme_path = themes_dir.join(name);
            if !theme_path.exists() {
                return Err(anyhow!("Theme directory not found: {}", theme_path.display()));
            }

            // Build Tera manually so template names always use forward slashes.
            // Tera::new() uses OS path separators which breaks {% include %}
            // on Windows (registers "partials\x.html" but include uses "partials/x.html").
            // Collect all templates first, then batch-add them.
            // add_raw_template() validates inheritance immediately and fails if
            // a child is added before its parent. add_raw_templates() defers
            // chain resolution until all templates are loaded.
            let mut templates = Vec::new();
            for path in collect_html_files(&theme_path) {
                let rel = path
                    .strip_prefix(&theme_path)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                let content = std::fs::read_to_string(&path)
                    .map_err(|e| anyhow!("Failed to read {}: {}", path.display(), e))?;
                templates.push((rel, content));
            }
            let mut tera = Tera::default();
            let refs: Vec<(&str, &str)> = templates.iter().map(|(n, c)| (n.as_str(), c.as_str())).collect();
            tera.add_raw_templates(refs)
                .map_err(|e| anyhow!("Failed to load templates in theme '{}': {}", name, e))?;

            engines.insert(name.to_string(), tera);
        }

        Ok(TemplateEngine { engines })
    }

    pub fn render(&self, theme: &str, template: &str, context: &Context) -> Result<String> {
        let engine = self
            .engines
            .get(theme)
            .ok_or_else(|| anyhow!("Theme not found: {}", theme))?;
        Ok(engine.render(template, context)?)
    }

    pub fn has_template(&self, theme: &str, template: &str) -> bool {
        self.engines
            .get(theme)
            .map(|t| t.get_template_names().any(|n| n == template))
            .unwrap_or(false)
    }
}

/// Recursively collect all `.html` files under a directory.
fn collect_html_files(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut result = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                result.extend(collect_html_files(&path));
            } else if path.extension().and_then(|e| e.to_str()) == Some("html") {
                result.push(path);
            }
        }
    }
    result
}

#[cfg(test)]
mod render_tests {
    use super::*;
    use tera::Context;

    /// Renders `partials/home_spaces.html` through the real Tera engine loaded
    /// from the scaffold theme and asserts that each archetype dispatches to
    /// the correct card partial while a plain (no-archetype) space falls back
    /// to the generic card branch.
    #[test]
    fn home_spaces_dispatches_archetype_cards() {
        let manifest_dir = env!("CARGO_MANIFEST_DIR");
        let themes_dir = std::path::Path::new(manifest_dir)
            .join("../../scaffold/themes");
        let engine = TemplateEngine::load(&themes_dir, &["vanilla-base"])
            .expect("failed to load vanilla-base theme");

        let ctx_value = serde_json::json!({
            "site": { "base_url": "" },
            "section": { "spaces": [
                {
                    "name": "Kernel Notes",
                    "slug": "kernel",
                    "base_path": "/b/kernel",
                    "description": "systems log",
                    "post_count": 3,
                    "space_type": "blog",
                    "archetype": "terminal",
                    "cover": "",
                    "cover_display": "dominant",
                    "latest_post": null
                },
                {
                    "name": "Field Dispatch",
                    "slug": "dispatch",
                    "base_path": "/b/dispatch",
                    "description": "essays",
                    "post_count": 5,
                    "space_type": "blog",
                    "archetype": "editorial",
                    "cover": "",
                    "cover_display": "dominant",
                    "latest_post": { "title": "On small counties", "date": "2026-04-24" }
                },
                {
                    "name": "Codex of Azeroth",
                    "slug": "codex",
                    "base_path": "/w/codex",
                    "description": "lore",
                    "post_count": 9,
                    "space_type": "wiki",
                    "archetype": "codex",
                    "cover": "",
                    "cover_display": "dominant",
                    "latest_post": null
                },
                {
                    "name": "Plain Blog",
                    "slug": "plain",
                    "base_path": "/b/plain",
                    "description": "nothing special",
                    "post_count": 1,
                    "space_type": "blog",
                    "archetype": "",
                    "cover": "",
                    "cover_display": "dominant",
                    "latest_post": null
                }
            ]}
        });
        let ctx = Context::from_serialize(&ctx_value)
            .expect("failed to build tera context");

        let out = engine
            .render("vanilla-base", "partials/home_spaces.html", &ctx)
            .expect("render failed");

        // Each archetype card class appears exactly once.
        assert_eq!(
            out.matches("space-card--terminal").count(),
            1,
            "expected exactly one terminal card; got:\n{out}"
        );
        assert_eq!(
            out.matches("space-card--editorial").count(),
            1,
            "expected exactly one editorial card; got:\n{out}"
        );
        assert_eq!(
            out.matches("space-card--codex").count(),
            1,
            "expected exactly one codex card; got:\n{out}"
        );

        // Exactly three spaces carry data-archetype (plain falls back to generic).
        assert_eq!(
            out.matches("data-archetype=\"").count(),
            3,
            "expected 3 data-archetype attributes (plain gets none); got:\n{out}"
        );

        // The plain space rendered via the generic branch.
        assert!(
            out.contains("Plain Blog"),
            "plain space name missing from output"
        );
        // Generic branch produces `class="space-card"` without an archetype modifier.
        assert!(
            out.contains(r#"class="space-card""#),
            "generic space-card class missing from output (plain blog should use fallback branch)"
        );

        // Sanity: all four space names appear in the output.
        assert!(out.contains("Kernel Notes"), "Kernel Notes missing");
        assert!(out.contains("Field Dispatch"), "Field Dispatch missing");
        assert!(out.contains("Codex of Azeroth"), "Codex of Azeroth missing");
    }
}
