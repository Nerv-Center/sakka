//! Recoverable project filesystem actions, independent of SQL lock lifetime.
//! Runtime coordination supplies the gate; journals never authorize callers.

mod actions;
mod cleanup;
mod journal;
mod manifest;
mod paths;

#[cfg(test)]
mod tests;
