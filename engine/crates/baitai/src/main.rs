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
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    worker::run(args.sakka_url, args.token, args.jobs, args.poll_interval)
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
    }
}
