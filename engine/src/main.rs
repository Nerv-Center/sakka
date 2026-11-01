/// Public URL of the hidden crawler trap link. It stays fixed: a new path would appear
/// in pages before crawlers holding a cached robots.txt know to avoid it, and following
/// the link blocks the crawler's IP.
#[cfg(feature = "serve")]
pub(crate) const CRAWLER_TRAP_PATH: &str = "/_sakka/crawler-trap";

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
#[cfg(feature = "serve")]
mod maintenance;
mod page_controls;
mod publication;
#[cfg(feature = "serve")]
mod site_themes;

#[cfg(feature = "serve")]
mod api;
#[cfg(all(feature = "serve", target_os = "linux"))]
mod sandbox;
#[cfg(feature = "serve")]
mod serve;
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

    match cli.command {
        Command::Init { name } => commands::init(&project_dir, name),
        Command::New { kind } => commands::new(&project_dir, kind),
        Command::Build { drafts, output } => builder::build(
            &project_dir,
            &output,
            drafts,
            &sakka_content::config::SiteOverrides::default(),
            &sakka_content::compiler::typst_compiler::default_spoiler_labels_json(),
            r#"[{"type":"spaces"}]"#,
            &[],                               // No standalone pages in CLI build (no DB access)
            None,                              // No canary in CLI build (no DB access)
            true,                              // minify
            None,                              // No preloaded DB data in CLI build (reads TOML)
            &std::collections::HashMap::new(), // No baitai variant manifest (no DB)
        )
        // Per-theme exclusions are already printed by `build()` itself
        // (and, per-theme, by `TemplateEngine::load_lenient`); the CLI's
        // exit code only needs success/failure.
        .map(|_report| ()),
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
        Command::Setup => commands::setup(&project_dir),
        #[cfg(feature = "serve")]
        Command::BaitaiKey { action } => commands::baitai_key(&project_dir, action),
    }
}
