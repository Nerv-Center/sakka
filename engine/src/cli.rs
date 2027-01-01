use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[cfg(all(test, feature = "serve"))]
mod baitai_key_tests;
#[cfg(all(test, feature = "serve"))]
mod operator_tests;
#[cfg(all(test, feature = "serve"))]
mod setup_tests;

#[derive(Parser)]
#[command(name = "sakka", about = "Typst-based static blog engine")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Create a Sakka site in the current directory. If there is one, replace its default theme
    /// and built-in addons with those of this version
    Init {
        /// Name of a new site [default: the folder's name]
        #[arg(short, long)]
        name: Option<String>,
    },
    /// Create a new post, category, or space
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
    /// Manage themes
    Theme {
        #[command(subcommand)]
        action: ThemeAction,
    },
    /// Start a local development server
    #[cfg(feature = "serve")]
    Serve {
        /// Port number
        #[arg(short, long, default_value_t = 4444)]
        port: u16,
        /// Bind address (default: 127.0.0.1)
        #[arg(short, long, default_value = "127.0.0.1")]
        bind: String,
        /// Watch for changes and rebuild
        #[arg(short, long)]
        watch: bool,
    },
    /// Manage the API authentication token
    Token {
        #[command(subcommand)]
        action: TokenAction,
    },
    /// Manage the one-time first-admin setup token
    SetupToken {
        #[command(subcommand)]
        action: SetupTokenAction,
    },
    /// Reset a user's password (emergency recovery when locked out)
    #[cfg(feature = "serve")]
    ResetPassword {
        /// Username of the account to reset
        username: String,
    },
    /// Report password-hash schemes across all accounts (argon2id vs legacy
    /// bcrypt) — run before removing the bcrypt verification path
    #[cfg(feature = "serve")]
    PasswordAudit,
    /// Manage locally assigned instance operator permissions
    #[cfg(feature = "serve")]
    Operator {
        #[command(subcommand)]
        action: OperatorAction,
    },
    /// Create an admin user and optionally enroll TOTP (headless setup)
    #[cfg(feature = "serve")]
    Setup {
        #[command(subcommand)]
        action: Option<SetupAction>,
    },
    /// Mint a baitai API key (submit or worker role) and print it once
    #[cfg(feature = "serve")]
    BaitaiKey {
        #[command(subcommand)]
        action: BaitaiKeyAction,
    },
}

#[cfg(feature = "serve")]
#[derive(Subcommand)]
pub enum SetupAction {
    /// Set up an authenticator app (TOTP) for an existing account
    Totp {
        /// Username of the account
        #[arg(allow_hyphen_values = true)] // usernames can start with one
        username: String,
    },
}

#[cfg(feature = "serve")]
#[derive(Subcommand)]
pub enum OperatorAction {
    /// Assign operator permission to an existing admin account
    Grant { username: String },
    /// Remove operator permission from an account
    Revoke { username: String },
    /// List explicit operator assignments
    List,
}

#[derive(Subcommand)]
pub enum ThemeAction {
    /// Scan user themes under themes/ for legacy Tera syntax the current
    /// Tera version rejects, and report what was found (or fix it with
    /// --write). Built-in scaffold themes (vanilla-base and friends) are
    /// always in sync with the binary and are skipped.
    Migrate {
        /// Apply the fixable rewrites instead of only reporting them
        #[arg(long)]
        write: bool,
    },
}

#[derive(Subcommand)]
pub enum TokenAction {
    /// Set an API token (reads from stdin or prompts interactively)
    Set,
    /// Generate a random API token and store its hash
    Generate,
    /// Remove the API token (disables authentication)
    Remove,
}

#[derive(Subcommand)]
pub enum SetupTokenAction {
    /// Generate a random first-admin setup token and store its hash
    Generate,
    /// Remove the setup token
    Remove,
}

#[cfg(feature = "serve")]
#[derive(Subcommand)]
pub enum BaitaiKeyAction {
    /// Create a key with a role ('submit' or 'worker') and a label. A submit
    /// key needs an owner and at least one --space, --all-spaces or
    /// --instance-media; it reaches only media its owner can read within that
    /// scope.
    Create {
        /// Key role: submit | worker
        #[arg(long)]
        role: String,
        /// Human label, e.g. "sakka" or "worker-gpu-1"
        #[arg(long)]
        label: String,
        /// Username of the account that owns a submit key
        #[arg(long)]
        owner: Option<String>,
        #[command(flatten)]
        scope: KeyScopeArgs,
    },
    /// Replace a submit key's owner and scope
    SetScope {
        /// Key id, as `sakka baitai-key list` shows it
        id: i64,
        /// Username of the account that owns the key
        #[arg(long)]
        owner: String,
        #[command(flatten)]
        scope: KeyScopeArgs,
    },
    /// List keys with their owner and scope
    List,
}

/// The spaces and files a submit key reaches.
#[cfg(feature = "serve")]
#[derive(clap::Args, Debug, Clone, Default)]
pub struct KeyScopeArgs {
    /// Space a submit key may reach (repeatable)
    #[arg(long = "space", conflicts_with = "all_spaces")]
    pub spaces: Vec<String>,
    /// Let a submit key reach every space its owner can read
    #[arg(long)]
    pub all_spaces: bool,
    /// Let a submit key reach media outside any space
    #[arg(long)]
    pub instance_media: bool,
}

#[derive(Subcommand)]
pub enum NewKind {
    /// Create a new space: sakka new space cooking
    Space {
        /// Space name
        name: String,
    },
    /// Create a new category: sakka new category cooking/japanese
    Category {
        /// Path as space/category
        path: String,
    },
    /// Create a new post: sakka new post cooking/japanese "Ramen Guide"
    Post {
        /// Path as space/category
        path: String,
        /// Post title
        title: String,
    },
    /// Create a new theme: sakka new theme dark-mode
    Theme {
        /// Theme name
        name: String,
        /// Base theme to copy from
        #[arg(long, default_value = crate::builder::BASE_THEME)]
        from: String,
    },
}
