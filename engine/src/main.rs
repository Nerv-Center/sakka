// sakka-db is empty without a backend feature, so without this the build fails
// with an unresolved import for every sakka_db item serve uses.
#[cfg(all(feature = "serve", not(any(feature = "sqlite", feature = "postgres"))))]
compile_error!(
    "The serve feature needs a database backend: enable the sqlite or postgres feature."
);

/// Public URL of the hidden crawler trap link. It stays fixed: a new path would appear
/// in pages before crawlers holding a cached robots.txt know to avoid it, and following
/// the link blocks the crawler's IP.
#[cfg(feature = "serve")]
pub(crate) const CRAWLER_TRAP_PATH: &str = "/_sakka/crawler-trap";

#[cfg(feature = "serve")]
mod blocking;
mod builder;
mod cache;
mod cli;
mod commands;
mod compiler_process;
#[cfg(feature = "serve")]
mod component_chrome;
#[cfg(test)]
mod dependency_regressions;
mod font_metadata;
#[cfg(test)]
mod http2_regression;
#[cfg(feature = "serve")]
mod layout_cascade;
// Kept apart from `cfg(test)` like `test_fifo` below.
#[cfg(test)]
#[cfg(feature = "serve")]
mod hang_guard;
#[cfg(test)]
mod log_capture;
#[cfg(feature = "serve")]
mod maintenance;
mod media_read;
#[cfg(feature = "serve")]
mod media_renames;
#[cfg(feature = "serve")]
mod mutation_store;
mod page_controls;
mod project_lock;
mod publication;
#[cfg(unix)]
mod server_account;
#[cfg(feature = "serve")]
mod site_config;
#[cfg(feature = "serve")]
mod site_themes;
#[cfg(feature = "serve")]
mod source_git;
#[cfg(feature = "serve")]
mod source_paths;
#[cfg(test)]
mod source_scan;
#[cfg(feature = "serve")]
mod table_sources;
// Only the tests of serve's modules use it. The bare cfg(test) stays on its own
// line: clippy's allow-unwrap-in-tests recognises no other form.
#[cfg(test)]
#[cfg(all(unix, feature = "serve"))]
mod test_fifo;

#[cfg(feature = "serve")]
mod api;
#[cfg(feature = "serve")]
mod post_schedules;
#[cfg(all(feature = "serve", target_os = "linux"))]
mod sandbox;
#[cfg(feature = "serve")]
mod serve;
#[cfg(feature = "serve")]
mod upgrade_documents;
#[cfg(feature = "serve")]
mod watcher;

use anyhow::Result;
use clap::Parser;

use cli::{Cli, Command};

/// Without a subscriber `tracing::warn!` prints nothing, so a command would
/// finish without saying what went wrong.
fn print_warnings_to_stderr() {
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::WARN)
        .with_target(false)
        .with_writer(std::io::stderr)
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stderr()))
        .without_time()
        .init();
}

fn main() -> Result<()> {
    if let Some(result) =
        compiler_process::worker::dispatch_worker(&std::env::args_os().collect::<Vec<_>>())
    {
        return result;
    }
    let cli = Cli::parse();
    let project_dir = std::env::current_dir()?;

    #[cfg(feature = "serve")]
    let sets_up_its_own_subscriber = matches!(cli.command, Command::Serve { .. });
    #[cfg(not(feature = "serve"))]
    let sets_up_its_own_subscriber = false;
    if !sets_up_its_own_subscriber {
        print_warnings_to_stderr();
    }

    #[cfg(unix)]
    server_account::enter(&project_dir, &cli.command)?;
    match cli.command {
        Command::Init { name } => commands::init(&project_dir, name),
        Command::New { kind } => commands::new(&project_dir, kind),
        Command::Build { drafts, output } => builder::build_cli(&project_dir, &output, drafts),
        #[cfg(feature = "serve")]
        Command::Serve { port, bind, watch } => {
            let output = project_dir.join("public");
            serve::run(project_dir, output, port, &bind, watch)
        }
        Command::Theme { action } => commands::theme(&project_dir, action),
        Command::Token { action } => commands::token(&project_dir, action),
        Command::SetupToken { action } => commands::setup_token(&project_dir, action),
        #[cfg(feature = "serve")]
        Command::ResetPassword { username } => commands::reset_password(&project_dir, &username),
        #[cfg(feature = "serve")]
        Command::PasswordAudit => commands::password_audit(&project_dir),
        #[cfg(feature = "serve")]
        Command::Operator { action } => commands::operator(&project_dir, action),
        #[cfg(feature = "serve")]
        Command::Setup { action: None } => commands::setup(&project_dir),
        #[cfg(feature = "serve")]
        Command::Setup {
            action: Some(cli::SetupAction::Totp { username }),
        } => commands::setup_totp(&project_dir, &username),
        #[cfg(feature = "serve")]
        Command::BaitaiKey { action } => commands::baitai_key(&project_dir, action),
    }
}
