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
            let pattern = format!("{}/**/*.html", theme_path.display());
            let tera = Tera::new(&pattern)
                .map_err(|e| anyhow!("Failed to load theme '{}': {}", name, e))?;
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
