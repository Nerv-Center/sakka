//! Recoverable project filesystem actions, independent of SQL lock lifetime.
//! Runtime coordination supplies the gate; journals never authorize callers.

mod actions;
mod cleanup;
mod gate;
mod journal;
mod manifest;
mod operation;
mod paths;
mod recovery;

#[cfg(test)]
mod tests;
