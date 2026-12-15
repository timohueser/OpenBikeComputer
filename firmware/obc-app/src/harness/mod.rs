//! The in-crate tests that reach crate-private `App` state directly, through `pub(crate)` access,
//! so no public accessor exists purely for tests.
//!
//! [`support`] holds the shared test helpers. It lives here because in-crate code cannot reach a
//! `tests/` module; the integration tests get the same file through a `#[path]` include in
//! `tests/common/mod.rs`, so there is one copy.

pub(crate) mod support;

mod quick_drawer;
mod screens;
mod upload;

mod copy_fit;
mod marquee;
mod nav;
mod route_import;
