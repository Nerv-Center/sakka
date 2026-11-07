//! baitai — the standalone media encoder worker.
//!
//! Polls a Sakka instance for AVIF/JXL/video encoding jobs, downloads the original,
//! encodes it (reusing the sakka-media encoders), and PUTs the variant back. It
//! never touches Sakka's database or storage directly — pure HTTP, authenticated
//! with a `baitai`-scoped API token.

use clap::Parser;

#[derive(Parser, Debug, Clone)]
#[command(name = "baitai", about = "Standalone media encoder worker for Sakka")]
struct Args {
    /// Job-source base URL. In cutover mode this is the baitai-hub's base URL
    /// (e.g. http://hub-host:4500); talking to Sakka directly it is Sakka's API
    /// base (e.g. http://localhost:4444/api). Job paths are joined onto this.
    #[arg(long, env = "SAKKA_URL")]
    sakka_url: String,

    /// Trusted Sakka media API base for hub-mode capability URLs, for example
    /// https://sakka.example/api. Absolute job URLs are refused without it.
    #[arg(long, env = "BAITAI_MEDIA_URL")]
    media_url: Option<String>,

    /// Worker auth token. In cutover mode a baitai-hub `worker`-role key (bk_...);
    /// talking to Sakka directly a `baitai`-scoped Sakka API token (POST
    /// /api/auth/tokens with scope=baitai). The SAKKA_BAITAI_TOKEN env name is
    /// historical — in cutover mode it carries the hub worker key.
    #[arg(long, env = "SAKKA_BAITAI_TOKEN")]
    token: String,

    /// Number of concurrent encode workers.
    #[arg(long, default_value_t = 2)]
    jobs: usize,

    /// Seconds to wait between polls when the queue is empty.
    #[arg(long, default_value_t = 5)]
    poll_interval: u64,

    /// Subprocess confinement policy for the render/transcode tools:
    /// `enforced` (confine, and REFUSE if the kernel can't — the default, since
    /// the worker runs untrusted media and is the top threat surface),
    /// `best-effort` (confine when possible, else warn and run), or `off`.
    #[arg(long, default_value = "enforced", env = "BAITAI_SANDBOX")]
    sandbox: String,
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    // Install the confinement policy process-wide before any worker thread can
    // spawn an encoder. In 'enforced' mode on a kernel without landlock, render
    // jobs are refused rather than run unconfined.
    let mode: sakka_media::convert::confine::SandboxMode = args
        .sandbox
        .parse()
        .map_err(|e: String| anyhow::anyhow!("--sandbox: {e}"))?;
    sakka_media::convert::confine::set_sandbox_mode(mode);
    worker::run(
        args.sakka_url,
        args.media_url,
        args.token,
        args.jobs,
        args.poll_interval,
    )
}

mod worker;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_required_args_with_defaults() {
        let a = Args::try_parse_from([
            "baitai",
            "--sakka-url",
            "http://localhost:4444/api",
            "--token",
            "secret",
        ])
        .unwrap();
        assert_eq!(a.sakka_url, "http://localhost:4444/api");
        assert_eq!(a.token, "secret");
        assert_eq!(a.jobs, 2);
        assert_eq!(a.poll_interval, 5);
        // The worker defaults closed — it is the top threat surface.
        assert_eq!(a.sandbox, "enforced");
    }

    #[test]
    fn sandbox_flag_parses_to_mode() {
        use sakka_media::convert::confine::SandboxMode;
        let a = Args::try_parse_from([
            "baitai",
            "--sakka-url",
            "u",
            "--token",
            "t",
            "--sandbox",
            "best-effort",
        ])
        .unwrap();
        assert_eq!(a.sandbox, "best-effort");
        assert_eq!(
            a.sandbox.parse::<SandboxMode>().unwrap(),
            SandboxMode::BestEffort
        );
        // The default string parses to the closed mode.
        assert_eq!(
            "enforced".parse::<SandboxMode>().unwrap(),
            SandboxMode::Enforced
        );
    }
}
