//! Request rate limiting.
//!
//! Two complementary primitives, each in its own submodule:
//! - [`ip::RateLimiter`] — fixed-window, keyed by client IP (auth endpoints).
//! - [`token::TokenBucket`] — token bucket, keyed by an arbitrary key such as a
//!   user id (per-user limits like the preview compiler).
//!
//! Both are re-exported here, so callers use `rate_limit::RateLimiter` /
//! `rate_limit::TokenBucket` without naming the submodule.

pub mod ip;
pub mod token;

pub use ip::RateLimiter;
pub use token::TokenBucket;
