//! Recoverable project filesystem actions, independent of SQL lock lifetime.
//! Runtime coordination supplies the gate; journals never authorize callers.

mod actions;
mod cleanup;
mod gate;
#[cfg(test)]
pub(crate) use gate::observe as gate_observe;
pub(crate) use gate::{ReadGate, WriteGate};
mod journal;
mod manifest;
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
