//! Landlock-based runtime sandbox.
//!
//! After config is loaded and before the server accepts connections, this
//! module restricts the process to only the filesystem paths and network
//! ports it actually needs.  A compromised dependency cannot read
//! `/etc/shadow`, write to arbitrary paths, or bind unexpected ports.
//!
//! Gracefully degrades on older kernels — logs a warning but does not
//! abort.  The host kernel determines support, not the container image.
//!
//! ABI coverage:
//!   V1 (5.13+)  — filesystem access control
//!   V4 (6.7+)   — network access control (bind/connect TCP)
//!
//! AlmaLinux 9 stock kernel (5.14) gets V1 only.  Cloud hosts with 6.7+
//! kernels get full network sandboxing even inside AlmaLinux containers.

use std::path::Path;

use landlock::{
    ABI, Access, AccessFs, AccessNet, NetPort, RestrictionStatus, Ruleset, RulesetAttr,
    RulesetCreatedAttr, RulesetError, RulesetStatus, path_beneath_rules,
};

/// Apply Landlock filesystem + network restrictions to the current process.
///
/// Call this **after** loading config and opening the DB, but **before**
/// `axum::serve` starts accepting connections.  All spawned threads and
/// child processes (avifenc, cjxl, ffmpeg) inherit the sandbox.
pub fn apply(
    project_dir: &Path,
    port: u16,
    worker_images: &[std::path::PathBuf],
) -> Result<(), RulesetError> {
    let abi = ABI::V5;

    // Paths the server legitimately needs read access to.
    let ro_paths: Vec<&Path> = [
        "/usr",
        "/lib",
        "/lib64",
        "/etc/ssl",
        "/etc/pki",
        "/etc/resolv.conf",
        "/etc/nsswitch.conf",
        "/etc/hosts",
        "/etc/ld.so.cache",
        "/proc/self",
        "/dev/null",
        "/dev/urandom",
    ]
    .iter()
    .map(Path::new)
    .filter(|p| p.exists())
    .collect();

    // Paths the server needs full read+write access to.
    let rw_paths: Vec<&Path> = [project_dir, Path::new("/tmp")]
        .into_iter()
        .filter(|p| p.exists())
        .collect();

    let status = Ruleset::default()
        .handle_access(AccessFs::from_all(abi))?
        .handle_access(AccessNet::from_all(abi))?
        .create()?
        .add_rules(path_beneath_rules(ro_paths, AccessFs::from_read(abi)))?
        // These exact executables may live outside the site and /usr. Their
        // children install a separate, strict worker policy before any input.
        // Do not grant the executable's parent directory or the live site to it.
        .add_rules(path_beneath_rules(
            worker_images.iter().filter(|path| path.is_file()),
            AccessFs::ReadFile | AccessFs::Execute,
        ))?
        .add_rules(path_beneath_rules(rw_paths, AccessFs::from_all(abi)))?
        // Server listen port
        .add_rule(NetPort::new(port, AccessNet::BindTcp))?
        // Outbound HTTPS (OIDC, package registry, IP reputation APIs)
        .add_rule(NetPort::new(443, AccessNet::ConnectTcp))?
        // Outbound HTTP (some OIDC/webhook endpoints)
        .add_rule(NetPort::new(80, AccessNet::ConnectTcp))?
        // DNS resolution (systemd-resolved, dnsmasq)
        .add_rule(NetPort::new(53, AccessNet::ConnectTcp))?
        .restrict_self()?;

    log_status(&status);
    Ok(())
}

fn log_status(status: &RestrictionStatus) {
    match &status.ruleset {
        RulesetStatus::FullyEnforced => {
            tracing::info!("Landlock sandbox active — filesystem and network restricted");
        }
        RulesetStatus::PartiallyEnforced => {
            tracing::warn!(
                "Landlock partially enforced — kernel lacks some features (network rules need 6.7+)"
            );
        }
        RulesetStatus::NotEnforced => {
            tracing::warn!(
                "Landlock not available on this kernel — running without runtime sandbox"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Landlock is Linux-only; these tests verify the API compiles and
    // the path filtering logic works. Actual enforcement is tested by
    // running the server on a Landlock-capable kernel.

    #[test]
    fn ro_paths_filter_nonexistent() {
        // Paths that don't exist should be silently skipped
        let paths: Vec<&Path> = ["/nonexistent_sakka_test_path"]
            .iter()
            .map(Path::new)
            .filter(|p| p.exists())
            .collect();
        assert!(paths.is_empty());
    }
}
