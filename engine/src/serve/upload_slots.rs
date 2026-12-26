//! Uploads that are being received share sixteen places in this server.
//! A place costs a connection and at most one temporary file. Loading a whole
//! file into memory needs a slot of `AppState::conversion_semaphore` as well.

use crate::serve::account_slots::AccountSlots;

const TOTAL: usize = 16;
const PER_ACCOUNT: usize = 4;

pub(crate) type UploadSlots = AccountSlots<TOTAL, PER_ACCOUNT>;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn four_accounts_fill_the_server_and_none_takes_more_than_four() {
        let slots = Arc::new(UploadSlots::default());
        let mut held = Vec::new();
        for account in 1..=4 {
            held.extend(std::iter::from_fn(|| slots.try_acquire(account)));
            assert_eq!(held.len() as i64, account * 4);
        }
        assert!(slots.try_acquire(5).is_none());
        drop(held.pop());
        assert!(slots.try_acquire(5).is_some());
    }
}
