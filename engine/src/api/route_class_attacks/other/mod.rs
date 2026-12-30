//! Anonymous requests that make the server verify a secret, stored files
//! served to readers, and the secrets file kept beside the configuration.
//!
//! Each test asserts the safe behaviour: a wrong secret spends the attempt
//! budget every server process shares, a stored SVG cannot run script in
//! the reader, and a secrets file the server cannot read is never deleted
//! or overwritten by a later save. The two-router setup in `quota_pair` is
//! shared with the sign-in protocol tests.

mod global_token;
pub(super) mod quota_pair;
mod secret_inventory;
mod secrets_file;
mod svg_media;
