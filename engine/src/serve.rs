use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;
use axum::Router;
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};

use crate::api;
use crate::builder;
use crate::config::SiteConfig;

pub struct AppState {
    pub project_dir: PathBuf,
    pub output_dir: PathBuf,
    pub api_token: Option<String>,
}

pub fn run(project_dir: PathBuf, output_dir: PathBuf, port: u16, watch: bool) -> Result<()> {
    let rt = tokio::runtime::Runtime::new()?;
    rt.block_on(async move {
        // Run initial build
        println!("Building site...");
        if let Err(e) = builder::build(&project_dir, &output_dir, false) {
            eprintln!("Build failed: {}", e);
        }

        let config = SiteConfig::load(&project_dir)?;

        let state = Arc::new(AppState {
            project_dir: project_dir.clone(),
            output_dir: output_dir.clone(),
            api_token: config.api_token,
        });

        // Set up file watcher
        if watch {
            let proj = project_dir.clone();
            let out = output_dir.clone();
            std::thread::spawn(move || {
                if let Err(e) = watch_and_rebuild(&proj, &out) {
                    eprintln!("File watcher error: {}", e);
                }
            });
        }

        let api_routes = api::router(state);

        // Serve static files, falling back to 404.html for missing paths
        let fallback = ServeDir::new(&output_dir)
            .not_found_service(ServeFile::new(output_dir.join("404.html")));

        // CMS SPA: serve web/dist/ at /_admin/, with SPA fallback to index.html
        let admin_dir = project_dir.join("web").join("dist");
        let admin_spa = ServeDir::new(&admin_dir)
            .not_found_service(ServeFile::new(admin_dir.join("index.html")));

        let app = Router::new()
            .nest("/api", api_routes)
            .nest_service("/_admin", admin_spa)
            .fallback_service(fallback)
            .layer(CorsLayer::permissive());

        let addr = format!("0.0.0.0:{}", port);
        println!("\nServing at http://localhost:{}/", port);
        println!("CMS at http://localhost:{}/_admin/", port);
        println!("API at http://localhost:{}/api/", port);
        if watch {
            println!("Watching for changes...");
        }

        let listener = tokio::net::TcpListener::bind(&addr).await?;
        axum::serve(listener, app).await?;

        Ok(())
    })
}

fn watch_and_rebuild(project_dir: &std::path::Path, output_dir: &std::path::Path) -> Result<()> {
    use notify::{Event, EventKind, RecursiveMode, Watcher};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    let (tx, rx) = mpsc::channel();

    let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
        if let Ok(event) = res {
            match event.kind {
                EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_) => {
                    let _ = tx.send(());
                }
                _ => {}
            }
        }
    })?;

    let content_dir = project_dir.join("content");
    let themes_dir = project_dir.join("themes");

    if content_dir.exists() {
        watcher.watch(&content_dir, RecursiveMode::Recursive)?;
    }
    if themes_dir.exists() {
        watcher.watch(&themes_dir, RecursiveMode::Recursive)?;
    }

    let mut last_build = Instant::now();
    let debounce = Duration::from_millis(500);

    loop {
        if rx.recv().is_ok() {
            // Debounce: drain any additional events
            while rx.recv_timeout(debounce).is_ok() {}

            if last_build.elapsed() < debounce {
                continue;
            }

            println!("\nChange detected, rebuilding...");
            match builder::build(project_dir, output_dir, false) {
                Ok(()) => println!("Rebuild complete."),
                Err(e) => eprintln!("Rebuild failed: {}", e),
            }
            last_build = Instant::now();
        }
    }
}
