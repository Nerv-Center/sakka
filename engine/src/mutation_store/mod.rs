//! Recoverable project filesystem actions, independent of SQL lock lifetime.
//! Runtime coordination supplies the gate; journals never authorize callers.

mod actions;
mod cleanup;
mod gate;
#[cfg(test)]
pub(crate) use gate::observe as gate_observe;
pub(crate) use gate::{ReadGate, WriteGate};

/// Take the project gate shared without the source-recovery check that
/// [`recovery::read`] adds. For work that reads no project source files but
/// must be ordered against revocations, which take the gate exclusively.
pub(crate) async fn shared_lease(project: &std::path::Path) -> anyhow::Result<ReadGate> {
    gate::shared(project).await
}
mod journal;
mod manifest;
pub(crate) use manifest::{move_metadata_bound, remove_metadata_bound};
pub(crate) mod operation;
mod paths;
pub(crate) mod recovery;

#[cfg(test)]
#[cfg(target_os = "linux")]
mod linux_security_tests;

#[cfg(test)]
pub(crate) mod test_support;
#[cfg(test)]
mod tests;
#[cfg(test)]
#[cfg(windows)]
mod windows_security_tests;
