//! Provider call allowances and bounded token-bucket admission.

use std::time::{Duration, Instant};

// ── Call budget ─────────────────────────────────────────────────────────────

/// A provider's published call allowance: `calls` per `per`.
///
/// These limits are declared rather than discovered because their *shape*
/// differs per provider and a daily allowance cannot be learned safely —
/// spend it exploring in the morning and you are refused until midnight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CallQuota {
    pub calls: u32,
    pub per: Duration,
}

/// AbuseIPDB's free tier. Paid plans are larger; see
/// `IpReputationConfig::abuseipdb_daily_quota` for the override.
pub(super) const ABUSEIPDB_DEFAULT_DAILY_QUOTA: u32 = 1_000;

/// GetIPIntel's free tier with a contact email, as its own docs state and
/// as the `GetIpIntel` comment above records: 15 requests/minute.
pub(super) const GETIPINTEL_DEFAULT_MINUTE_QUOTA: u32 = 15;

impl CallQuota {
    pub(super) fn per_day(calls: u32) -> Self {
        Self {
            calls,
            per: Duration::from_secs(24 * 3600),
        }
    }
    pub(super) fn per_minute(calls: u32) -> Self {
        Self {
            calls,
            per: Duration::from_secs(60),
        }
    }

    /// Sustained refill rate, in calls per second.
    fn refill_per_sec(&self) -> f64 {
        let secs = self.per.as_secs_f64();
        if secs <= 0.0 {
            return 0.0;
        }
        f64::from(self.calls) / secs
    }

    /// How many calls may land back to back: one minute's worth of the
    /// sustained rate, floored at 1 and capped at the whole allowance.
    ///
    /// For a per-minute allowance this is the provider's own window, so a
    /// flurry of first-time visitors is served exactly as the provider
    /// intends. For a per-DAY allowance it comes out at 1, and that is the
    /// point: a bucket able to burst a full day's quota would let us spend
    /// 1,000 calls at once and then another 1,000 as it refilled — up to
    /// 2,000 inside the provider's own fixed 24-hour accounting window,
    /// which is the refusal this whole mechanism exists to avoid.
    pub(super) fn burst_capacity(&self) -> u32 {
        let per_minute = self.refill_per_sec() * 60.0;
        (per_minute.floor() as u32).clamp(1, self.calls.max(1))
    }
}

/// Keeps a provider's call rate inside the allowance it publishes, so the
/// limit is something this instance observes rather than something it
/// discovers by being refused.
///
/// Backed by the crate's existing `TokenBucket` (single-keyed): a burst up
/// to `burst_capacity`, then the sustained rate. Being over budget is a
/// designed, reportable state — see `is_exhausted`, which the firewall
/// status surfaces — not a failure, so it never touches the circuit
/// breaker.
pub(super) struct CallBudget {
    pub(super) quota: CallQuota,
    bucket: crate::rate_limit::token::TokenBucket<()>,
    /// Whether the most recent decision was a refusal. Only there so the
    /// log fires on the transition into and out of being over budget,
    /// instead of once per skipped request.
    exhausted: std::sync::atomic::AtomicBool,
}

impl CallBudget {
    pub(super) fn new(quota: CallQuota) -> Self {
        Self {
            bucket: crate::rate_limit::token::TokenBucket::new(
                quota.burst_capacity(),
                quota.refill_per_sec(),
            ),
            quota,
            exhausted: std::sync::atomic::AtomicBool::new(false),
        }
    }

    /// Spend one call if the budget allows. Takes `now` so the refill maths
    /// is testable without waiting out a real window.
    pub(super) fn allow_at(&self, provider: &'static str, now: Instant) -> bool {
        use std::sync::atomic::Ordering;
        let allowed = self.bucket.check_at((), now);
        // `swap` rather than load-then-store: two threads arriving at the
        // same edge must produce one log line, not two.
        if self.exhausted.swap(!allowed, Ordering::AcqRel) != !allowed {
            if allowed {
                tracing::info!(provider, "reputation provider back inside its call budget");
            } else {
                tracing::warn!(
                    provider,
                    calls = self.quota.calls,
                    per_secs = self.quota.per.as_secs(),
                    "reputation provider call budget spent — skipping it rather than being refused"
                );
            }
        }
        allowed
    }

    /// Whether the budget is currently spent. Read by the firewall status
    /// so an admin sees "quota spent" as a state instead of inferring it
    /// from a quiet layer.
    pub(super) fn is_exhausted(&self) -> bool {
        self.exhausted.load(std::sync::atomic::Ordering::Acquire)
    }
}
