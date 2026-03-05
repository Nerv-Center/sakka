use std::io::{self, BufRead, Write};
use std::path::Path;

use anyhow::{anyhow, Result};

use crate::cli::{NewKind, TokenAction};
use sakka_content::config::SiteConfig;

// Embedded scaffold files
const SCAFFOLD_SAKKA_TOML: &str = include_str!("../scaffold/sakka.toml");
const SCAFFOLD_BASE_HTML: &str = include_str!("../scaffold/themes/default/base.html");
const SCAFFOLD_POST_HTML: &str = include_str!("../scaffold/themes/default/post.html");
const SCAFFOLD_SPACE_INDEX_HTML: &str =
    include_str!("../scaffold/themes/default/space_index.html");
const SCAFFOLD_CATEGORY_INDEX_HTML: &str =
    include_str!("../scaffold/themes/default/category_index.html");
const SCAFFOLD_TAG_INDEX_HTML: &str = include_str!("../scaffold/themes/default/tag_index.html");
const SCAFFOLD_HOME_HTML: &str = include_str!("../scaffold/themes/default/home.html");
const SCAFFOLD_404_HTML: &str = include_str!("../scaffold/themes/default/404.html");
const SCAFFOLD_STYLE_CSS: &str = include_str!("../scaffold/themes/default/static/style.css");
const SCAFFOLD_COMPONENTS_JS: &str =
    include_str!("../scaffold/themes/default/static/components.js");
const SCAFFOLD_HIGHLIGHT_JS: &str =
    include_str!("../scaffold/themes/default/static/highlight.min.js");
const SCAFFOLD_HIGHLIGHT_CSS: &str =
    include_str!("../scaffold/themes/default/static/highlight.min.css");
const SCAFFOLD_HIGHLIGHT_INIT_JS: &str =
    include_str!("../scaffold/themes/default/static/highlight-init.js");
const SCAFFOLD_SPACE_TOML: &str = include_str!("../scaffold/content/example/_space.toml");
const SCAFFOLD_CATEGORY_TOML: &str =
    include_str!("../scaffold/content/example/general/_category.toml");
const SCAFFOLD_HELLO_WORLD: &str =
    include_str!("../scaffold/content/example/general/hello-world.typ");

pub fn init(project_dir: &Path, name: Option<String>) -> Result<()> {
    let site_name = name.unwrap_or_else(|| {
        project_dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("My Blog")
            .to_string()
    });

    // Write sakka.toml
    let config = SCAFFOLD_SAKKA_TOML.replace("{{site_name}}", &site_name);
    std::fs::write(project_dir.join("sakka.toml"), config)?;

    // Write theme files
    let theme_dir = project_dir.join("themes/default");
    let static_dir = theme_dir.join("static");
    std::fs::create_dir_all(&static_dir)?;

    std::fs::write(theme_dir.join("base.html"), SCAFFOLD_BASE_HTML)?;
    std::fs::write(theme_dir.join("post.html"), SCAFFOLD_POST_HTML)?;
    std::fs::write(
        theme_dir.join("space_index.html"),
        SCAFFOLD_SPACE_INDEX_HTML,
    )?;
    std::fs::write(
        theme_dir.join("category_index.html"),
        SCAFFOLD_CATEGORY_INDEX_HTML,
    )?;
    std::fs::write(theme_dir.join("tag_index.html"), SCAFFOLD_TAG_INDEX_HTML)?;
    std::fs::write(theme_dir.join("home.html"), SCAFFOLD_HOME_HTML)?;
    std::fs::write(theme_dir.join("404.html"), SCAFFOLD_404_HTML)?;
    std::fs::write(static_dir.join("style.css"), SCAFFOLD_STYLE_CSS)?;
    std::fs::write(static_dir.join("components.js"), SCAFFOLD_COMPONENTS_JS)?;
    std::fs::write(static_dir.join("highlight.min.js"), SCAFFOLD_HIGHLIGHT_JS)?;
    std::fs::write(static_dir.join("highlight.min.css"), SCAFFOLD_HIGHLIGHT_CSS)?;
    std::fs::write(
        static_dir.join("highlight-init.js"),
        SCAFFOLD_HIGHLIGHT_INIT_JS,
    )?;

    // Write example content
    let example_dir = project_dir.join("content/example/general");
    std::fs::create_dir_all(&example_dir)?;
    std::fs::write(
        project_dir.join("content/example/_space.toml"),
        SCAFFOLD_SPACE_TOML,
    )?;
    std::fs::write(example_dir.join("_category.toml"), SCAFFOLD_CATEGORY_TOML)?;
    std::fs::write(example_dir.join("hello-world.typ"), SCAFFOLD_HELLO_WORLD)?;

    println!("Initialized Sakka site: {}", site_name);
    println!("\nNext steps:");
    println!("  sakka build       # Build the site");
    println!("  sakka serve       # Start dev server");
    println!("  sakka new space   # Create a new space");

    Ok(())
}

pub fn new(project_dir: &Path, kind: NewKind) -> Result<()> {
    match kind {
        NewKind::Space { name } => new_space(project_dir, &name),
        NewKind::Category { path } => new_category(project_dir, &path),
        NewKind::Post { path, title } => new_post(project_dir, &path, &title),
        NewKind::Theme { name, from } => new_theme(project_dir, &name, &from),
    }
}

fn new_space(project_dir: &Path, name: &str) -> Result<()> {
    let slug = slug::slugify(name);
    let dir = project_dir.join("content").join(&slug);

    if dir.exists() {
        return Err(anyhow!("Space '{}' already exists", slug));
    }

    std::fs::create_dir_all(&dir)?;
    std::fs::write(
        dir.join("_space.toml"),
        format!("name = \"{}\"\n", name),
    )?;

    println!("Created space: content/{}/", slug);
    Ok(())
}

fn new_category(project_dir: &Path, path: &str) -> Result<()> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 2 {
        return Err(anyhow!(
            "Category path must be space/category, got: {}",
            path
        ));
    }

    let space_slug = parts[0];
    let category_name = parts[1];
    let category_slug = slug::slugify(category_name);

    let space_dir = project_dir.join("content").join(space_slug);
    if !space_dir.exists() {
        return Err(anyhow!("Space '{}' does not exist", space_slug));
    }

    let cat_dir = space_dir.join(&category_slug);
    if cat_dir.exists() {
        return Err(anyhow!("Category '{}' already exists", category_slug));
    }

    std::fs::create_dir_all(&cat_dir)?;
    std::fs::write(
        cat_dir.join("_category.toml"),
        format!("name = \"{}\"\n", category_name),
    )?;

    println!("Created category: content/{}/{}/", space_slug, category_slug);
    Ok(())
}

fn new_post(project_dir: &Path, path: &str, title: &str) -> Result<()> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 2 {
        return Err(anyhow!(
            "Post path must be space/category, got: {}",
            path
        ));
    }

    let space_slug = parts[0];
    let category_slug = parts[1];
    let post_slug = slug::slugify(title);

    let cat_dir = project_dir
        .join("content")
        .join(space_slug)
        .join(category_slug);
    if !cat_dir.exists() {
        return Err(anyhow!(
            "Category '{}/{}' does not exist",
            space_slug,
            category_slug
        ));
    }

    let post_path = cat_dir.join(format!("{}.typ", post_slug));
    if post_path.exists() {
        return Err(anyhow!("Post '{}' already exists", post_slug));
    }

    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let content = format!(
        r#"---
title = "{}"
date = "{}"
tags = []
draft = true
# type = "page"
# series = "series-slug"
# episode = 1
# refs = ["{}/{}/some-post"]
---

= {}

Write your content here.
"#,
        title, today, space_slug, category_slug, title
    );

    std::fs::write(&post_path, content)?;
    println!(
        "Created post: content/{}/{}/{}.typ",
        space_slug, category_slug, post_slug
    );

    Ok(())
}

fn new_theme(project_dir: &Path, name: &str, from: &str) -> Result<()> {
    let slug = slug::slugify(name);
    let themes_dir = project_dir.join("themes");
    let target = themes_dir.join(&slug);

    if target.exists() {
        return Err(anyhow!("Theme '{}' already exists", slug));
    }

    let source = themes_dir.join(from);
    if !source.exists() {
        return Err(anyhow!("Base theme '{}' not found", from));
    }

    copy_dir_recursive(&source, &target)?;

    println!("Created theme: themes/{}/", slug);
    if from != "default" {
        println!("  (based on '{}')", from);
    }
    Ok(())
}

pub fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if src_path.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else {
            std::fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

pub fn token(project_dir: &Path, action: TokenAction) -> Result<()> {
    match action {
        TokenAction::Set => token_set(project_dir),
        TokenAction::Generate => token_generate(project_dir),
        TokenAction::Remove => token_remove(project_dir),
    }
}

fn token_set(project_dir: &Path) -> Result<()> {
    let mut config = SiteConfig::load(project_dir)?;

    eprint!("Enter API token: ");
    io::stderr().flush()?;
    let mut token = String::new();
    io::stdin().lock().read_line(&mut token)?;
    let token = token.trim();

    if token.is_empty() {
        return Err(anyhow!("Token cannot be empty"));
    }

    let hash = bcrypt::hash(token, bcrypt::DEFAULT_COST)?;
    config.api_token_hash = Some(hash);

    config.save(project_dir)?;

    println!("API token hash saved to .secrets.toml");
    Ok(())
}

fn token_generate(project_dir: &Path) -> Result<()> {
    use rand::RngExt;

    let mut config = SiteConfig::load(project_dir)?;

    let token: String = rand::rng()
        .sample_iter(rand::distr::Alphanumeric)
        .take(48)
        .map(char::from)
        .collect();

    let hash = bcrypt::hash(&token, bcrypt::DEFAULT_COST)?;
    config.api_token_hash = Some(hash);

    config.save(project_dir)?;

    println!("Generated API token (save this — it cannot be recovered):\n");
    println!("  {}", token);
    println!("\nHash saved to .secrets.toml");
    Ok(())
}

fn token_remove(project_dir: &Path) -> Result<()> {
    let mut config = SiteConfig::load(project_dir)?;

    if config.api_token_hash.is_none() {
        println!("No API token configured.");
        return Ok(());
    }

    config.api_token_hash = None;

    config.save(project_dir)?;

    println!("API token removed. All write endpoints are now unprotected.");
    Ok(())
}

#[cfg(feature = "serve")]
pub fn reset_password(project_dir: &Path, username: &str) -> Result<()> {
    eprint!("New password for '{}': ", username);
    io::stderr().flush()?;
    let mut password = String::new();
    io::stdin().lock().read_line(&mut password)?;
    let password = password.trim();

    if password.is_empty() {
        return Err(anyhow!("Password cannot be empty"));
    }
    if password.len() < 8 {
        return Err(anyhow!("Password must be at least 8 characters"));
    }
    if password.len() > 72 {
        return Err(anyhow!("Password must be at most 72 characters"));
    }

    let new_hash = bcrypt::hash(password, bcrypt::DEFAULT_COST)?;

    let rt = tokio::runtime::Runtime::new()?;
    let found = rt.block_on(async {
        let pool = sakka_db::init(project_dir).await?;
        sakka_db::users::update_password(&pool, username, &new_hash).await
    })?;

    if found {
        println!("Password updated for '{}'.", username);
    } else {
        println!("User '{}' not found.", username);
    }

    Ok(())
}
