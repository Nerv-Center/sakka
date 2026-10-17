//! Shared page-window clamp for paginated list endpoints.
//!
//! Every paginated list handler accepts a caller-supplied `limit` and
//! `offset` and passes them straight into a SQL `LIMIT`/`OFFSET`. SQLite
//! treats a *negative* `LIMIT` as "no limit" — so a bare
//! `limit.unwrap_or(default).min(cap)` bounds the page size from above
//! only; a caller sending `?limit=-1` sails under that missing floor and
//! gets the entire table back instead of a page. That bug reached ten
//! handlers before it was caught, one of them reachable unauthenticated.
//!
//! `clamp_limit` and `clamp_page` apply the floor unconditionally, so the
//! safe form is the only form a handler can reach for.
//!
//! Reach for `clamp_page` when the handler exposes both `limit` and
//! `offset`, and `clamp_limit` when it exposes only a limit (a handler
//! deriving its offset some other way — from a page number, say — clamps
//! the limit here and keeps its own offset arithmetic).
//!
//! Both take `Option<i64>`. A handler whose params are `Option<usize>`
//! cannot reach this module, and does not need to: an unsigned param
//! rejects a negative value during deserialization, so the request fails
//! before a handler ever runs.

/// Clamps a caller-supplied `limit` to `[1, cap]`, defaulting when absent.
///
/// The floor of 1 is not optional: a *negative* limit passed straight
/// through to SQLite's `LIMIT` clause is interpreted as unbounded rather
/// than rejected. Zero is floored for a different, non-security reason —
/// a page of nothing is never what a caller wants, and `LIMIT 0` would
/// return an empty page that reads like an empty table.
#[must_use]
pub fn clamp_limit(limit: Option<i64>, default: i64, cap: i64) -> i64 {
    limit.unwrap_or(default).clamp(1, cap)
}

/// Clamps a caller-supplied page window (`limit` + `offset`) to a safe
/// range: `limit` is floored to 1 and capped at `cap` (defaulting when
/// absent); `offset` is floored to 0 (defaulting when absent).
///
/// The offset floor matters beyond SQL: a handler that pages an in-memory
/// collection with `.skip(offset as usize)` would turn a negative offset
/// into a near-`usize::MAX` skip, silently yielding an empty page.
#[must_use]
pub fn clamp_page(limit: Option<i64>, offset: Option<i64>, default: i64, cap: i64) -> (i64, i64) {
    (clamp_limit(limit, default, cap), offset.unwrap_or(0).max(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negative_limit_floors_to_one() {
        assert_eq!(
            clamp_limit(Some(-1), 100, 500),
            1,
            "a negative limit must not reach SQLite as unbounded"
        );
    }

    #[test]
    fn zero_limit_floors_to_one() {
        assert_eq!(clamp_limit(Some(0), 100, 500), 1);
    }

    #[test]
    fn absent_limit_uses_default() {
        assert_eq!(clamp_limit(None, 100, 500), 100);
    }

    #[test]
    fn above_cap_limit_clamps_to_cap() {
        assert_eq!(clamp_limit(Some(1_000_000), 100, 500), 500);
    }

    #[test]
    fn in_range_limit_passes_through() {
        assert_eq!(clamp_limit(Some(42), 100, 500), 42);
    }

    #[test]
    fn negative_offset_floors_to_zero() {
        let (_, offset) = clamp_page(Some(50), Some(-1), 100, 500);
        assert_eq!(offset, 0);
    }

    #[test]
    fn absent_offset_defaults_to_zero() {
        let (_, offset) = clamp_page(Some(50), None, 100, 500);
        assert_eq!(offset, 0);
    }

    #[test]
    fn positive_offset_passes_through() {
        let (_, offset) = clamp_page(Some(50), Some(120), 100, 500);
        assert_eq!(offset, 120);
    }

    #[test]
    fn clamp_page_applies_the_same_limit_floor_as_clamp_limit() {
        assert_eq!(clamp_page(Some(-1), Some(-1), 100, 500), (1, 0));
    }
}
