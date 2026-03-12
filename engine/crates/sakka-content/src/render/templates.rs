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
