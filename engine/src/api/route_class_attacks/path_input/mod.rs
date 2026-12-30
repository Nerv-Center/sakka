//! Names from requests that reach a file outside the folder they were meant
//! for, alias another file on Windows or macOS, or leave a stored name that
//! makes every later site build fail.
//!
//! Each test sends the request as an account the route admits and asserts
//! the safe result: the name is refused, or nothing is written or read under
//! it, and the site still builds. A marker file that must not be read is
//! placed in a folder beside the project, never inside it.

mod addresses;
mod support;
