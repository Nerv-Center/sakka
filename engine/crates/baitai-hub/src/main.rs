//! The baitai-hub binary: a thin wrapper that serves the hub router and mints
//! API keys. All HTTP behaviour lives in the `baitai_hub` library so tests drive
//! the router in-process; this file is just CLI + wiring.

use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};

use baitai_hub::auth::sha256_hex;
use baitai_hub::{db, HubState};

#[derive(Parser)]
#[command(name = "baitai-hub", about = "Standalone baitai job hub")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run the HTTP server.
    Serve {
        /// Path to the hub's sqlite database (created if missing).
        #[arg(long, env = "BAITAI_HUB_DB", default_value = "baitai-hub.db")]
        db: PathBuf,
        /// Address to bind, `host:port`.
        #[arg(long, env = "BAITAI_HUB_BIND", default_value = "127.0.0.1:4500")]
        bind: String,
    },
    /// Manage API keys.
    Keys {
        #[command(subcommand)]
        command: KeysCommand,
    },
}

#[derive(Subcommand)]
enum KeysCommand {
    /// Generate a new API key, store its hash, and print the raw key once.
    Create {
        /// Role for the key: `submit`, `worker`, or `admin`.
        #[arg(long)]
        role: String,
        /// Human-readable label (e.g. who or what holds the key).
        #[arg(long)]
        label: String,
        /// Path to the hub's sqlite database (created if missing).
        #[arg(long, env = "BAITAI_HUB_DB", default_value = "baitai-hub.db")]
        db: PathBuf,
    },
}

/// Generate a random API key of the form `bk_<48 alphanumerics>`.
fn generate_key() -> String {
    use rand::RngExt;
    let suffix: String = rand::rng()
        .sample_iter(rand::distr::Alphanumeric)
        .take(48)
        .map(char::from)
        .collect();
    format!("bk_{suffix}")
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Serve { db, bind } => serve(db, bind).await,
        Command::Keys {
            command: KeysCommand::Create { role, label, db },
        } => create_key(db, role, label).await,
    }
}

async fn serve(db_path: PathBuf, bind: String) -> Result<()> {
    let pool = db::init(&db_path)
        .await
        .with_context(|| format!("opening hub DB at {}", db_path.display()))?;
    let app = baitai_hub::router(HubState::new(pool));
    let listener = tokio::net::TcpListener::bind(&bind)
        .await
        .with_context(|| format!("binding {bind}"))?;
    println!("baitai-hub listening on {bind}");
    axum::serve(listener, app).await.context("server error")?;
    Ok(())
}

async fn create_key(db_path: PathBuf, role: String, label: String) -> Result<()> {
    // Validate the role before touching the DB — a bad role must never be stored.
    if !matches!(role.as_str(), "submit" | "worker" | "admin") {
        anyhow::bail!("role must be one of: submit, worker, admin");
    }
    let pool = db::init(&db_path)
        .await
        .with_context(|| format!("opening hub DB at {}", db_path.display()))?;
    let raw = generate_key();
    db::keys::create(&pool, &sha256_hex(&raw), &role, &label)
        .await
        .context("storing the new key")?;
    // The raw key is shown ONCE — only its hash is persisted.
    println!("{raw}");
    eprintln!("created {role} key '{label}' (store the key above; it is not recoverable)");
    Ok(())
}
