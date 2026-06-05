//! Sakka Security — request-level protection for the Sakka engine.
//!
//! Six independent layers:
//! - **Rate limiting** — per-IP fixed-window + per-key token-bucket limiters
//! - **Login backoff** — per-username exponential delay on failed attempts
//! - **Crawler control** — bot classification, robots.txt, honeypots, canary tokens
//! - **IP reputation** — AbuseIPDB, CrowdSec, Tor, VPN, GeoIP
//! - **Security headers** — CSP, HSTS, X-Frame-Options, etc.

pub mod crawlers;
pub mod ip_reputation;
pub mod login_backoff;
pub mod rate_limit;
pub mod security_headers;
