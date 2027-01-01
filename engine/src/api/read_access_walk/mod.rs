//! Read-access walk: every GET route, requested through the real router and
//! database by actors who may and may not see each seeded item.
//!
//! The world (`world.rs`) seeds a private, an unlisted and a public space,
//! each holding posts in every state, media, a page, a theme, Git history,
//! a member and an invitation, plus instance-level items. Each item carries a
//! unique marker string; `markers.rs` states which actors may see it. A route
//! fixture (`fixtures/`) gives concrete URIs; the runner (`walk.rs`) checks a
//! control actor sees the expected marker, then fails on any marker an
//! attacker may not see, and on a response that tells a private item apart
//! from one that never existed. `coverage.rs` fails when a GET route has
//! neither a fixture nor a written exemption. `public_output.rs` runs the
//! site build through its route and searches the output after each change
//! that must withdraw content from it. The tests that change their world
//! (`public_output.rs` and the write walk in `existence.rs`) each get a
//! restored copy of one world captured per test process (`captured.rs`); the
//! route checks share one built world (`walk.rs`).
//!
//! `get_writes.rs` sends every fixture's GET requests on restored copies as
//! a page on a sibling origin makes a signed-in browser send them, and fails
//! on any change to a table row or project file it does not list as made on
//! purpose.
//!
//! `name_walk.rs` sends each route names a filesystem reads as another file
//! and fails on any that reads one.
//!
//! The walk finds what the seeded items and the listed actors can reach. It
//! does not cover write routes, WebSocket upgrades, or data this world does
//! not seed.

mod captured;
mod coverage;
mod existence;
mod fixtures;
mod get_writes;
mod markers;
mod name_walk;
mod parity;
mod public_output;
mod walk;
mod world;
