use std::path::Path;

use anyhow::{anyhow, Result};

use crate::cli::NewKind;

// Embedded scaffold files
const SCAFFOLD_SAKKA_TOML: &str = include_str!("../scaffold/sakka.toml");
const SCAFFOLD_BASE_HTML: &str = include_str!("../scaffold/themes/default/base.html");
const SCAFFOLD_POST_HTML: &str = include_str!("../scaffold/themes/default/post.html");
const SCAFFOLD_SUBBLOG_INDEX_HTML: &str =
    include_str!("../scaffold/themes/default/subblog_index.html");
const SCAFFOLD_CATEGORY_INDEX_HTML: &str =
    include_str!("../scaffold/themes/default/category_index.html");
const SCAFFOLD_TAG_INDEX_HTML: &str = include_str!("../scaffold/themes/default/tag_index.html");
const SCAFFOLD_HOME_HTML: &str = include_str!("../scaffold/themes/default/home.html");
const SCAFFOLD_404_HTML: &str = include_str!("../scaffold/themes/default/404.html");
const SCAFFOLD_STYLE_CSS: &str = include_str!("../scaffold/themes/default/static/style.css");
const SCAFFOLD_COMPONENTS_JS: &str =
    include_str!("../scaffold/themes/default/static/components.js");
const SCAFFOLD_SUBBLOG_TOML: &str = include_str!("../scaffold/content/example/_subblog.toml");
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
        theme_dir.join("subblog_index.html"),
        SCAFFOLD_SUBBLOG_INDEX_HTML,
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

    // Write example content
    let example_dir = project_dir.join("content/example/general");
    std::fs::create_dir_all(&example_dir)?;
    std::fs::write(
        project_dir.join("content/example/_subblog.toml"),
        SCAFFOLD_SUBBLOG_TOML,
    )?;
    std::fs::write(example_dir.join("_category.toml"), SCAFFOLD_CATEGORY_TOML)?;
    std::fs::write(example_dir.join("hello-world.typ"), SCAFFOLD_HELLO_WORLD)?;

    println!("Initialized Sakka site: {}", site_name);
    println!("\nNext steps:");
    println!("  sakka build       # Build the site");
    println!("  sakka serve       # Start dev server");
    println!("  sakka new subblog # Create a new subblog");

    Ok(())
}

pub fn new(project_dir: &Path, kind: NewKind) -> Result<()> {
    match kind {
        NewKind::Subblog { name } => new_subblog(project_dir, &name),
        NewKind::Category { path } => new_category(project_dir, &path),
        NewKind::Post { path, title } => new_post(project_dir, &path, &title),
    }
}

fn new_subblog(project_dir: &Path, name: &str) -> Result<()> {
    let slug = slug::slugify(name);
    let dir = project_dir.join("content").join(&slug);

    if dir.exists() {
        return Err(anyhow!("Subblog '{}' already exists", slug));
    }

    std::fs::create_dir_all(&dir)?;
    std::fs::write(
        dir.join("_subblog.toml"),
        format!("name = \"{}\"\n", name),
    )?;

    println!("Created subblog: content/{}/", slug);
    Ok(())
}

fn new_category(project_dir: &Path, path: &str) -> Result<()> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 2 {
        return Err(anyhow!(
            "Category path must be subblog/category, got: {}",
            path
        ));
    }

    let subblog_slug = parts[0];
    let category_name = parts[1];
    let category_slug = slug::slugify(category_name);

    let subblog_dir = project_dir.join("content").join(subblog_slug);
    if !subblog_dir.exists() {
        return Err(anyhow!("Subblog '{}' does not exist", subblog_slug));
    }

    let cat_dir = subblog_dir.join(&category_slug);
    if cat_dir.exists() {
        return Err(anyhow!("Category '{}' already exists", category_slug));
    }

    std::fs::create_dir_all(&cat_dir)?;
    std::fs::write(
        cat_dir.join("_category.toml"),
        format!("name = \"{}\"\n", category_name),
    )?;

    println!("Created category: content/{}/{}/", subblog_slug, category_slug);
    Ok(())
}

fn new_post(project_dir: &Path, path: &str, title: &str) -> Result<()> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 2 {
        return Err(anyhow!(
            "Post path must be subblog/category, got: {}",
            path
        ));
    }

    let subblog_slug = parts[0];
    let category_slug = parts[1];
    let post_slug = slug::slugify(title);

    let cat_dir = project_dir
        .join("content")
        .join(subblog_slug)
        .join(category_slug);
    if !cat_dir.exists() {
        return Err(anyhow!(
            "Category '{}/{}' does not exist",
            subblog_slug,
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
        title, today, subblog_slug, category_slug, title
    );

    std::fs::write(&post_path, content)?;
    println!(
        "Created post: content/{}/{}/{}.typ",
        subblog_slug, category_slug, post_slug
    );

    Ok(())
}
