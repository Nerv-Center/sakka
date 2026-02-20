use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "sakka", about = "Typst-based static blog engine")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Initialize a new Sakka site in the current directory
    Init {
        /// Site name
        #[arg(short, long)]
        name: Option<String>,
    },
    /// Create a new post, category, or subblog
    New {
        #[command(subcommand)]
        kind: NewKind,
    },
    /// Build the site to the output directory
    Build {
        /// Include draft posts
        #[arg(long)]
        drafts: bool,
        /// Output directory
        #[arg(short, long, default_value = "public")]
        output: PathBuf,
    },
    /// Start a local development server
    #[cfg(feature = "serve")]
    Serve {
        /// Port number
        #[arg(short, long, default_value_t = 4444)]
        port: u16,
        /// Watch for changes and rebuild
        #[arg(short, long)]
        watch: bool,
    },
}

#[derive(Subcommand)]
pub enum NewKind {
    /// Create a new subblog: sakka new subblog cooking
    Subblog {
        /// Subblog name
        name: String,
    },
    /// Create a new category: sakka new category cooking/japanese
    Category {
        /// Path as subblog/category
        path: String,
    },
    /// Create a new post: sakka new post cooking/japanese "Ramen Guide"
    Post {
        /// Path as subblog/category
        path: String,
        /// Post title
        title: String,
    },
}
