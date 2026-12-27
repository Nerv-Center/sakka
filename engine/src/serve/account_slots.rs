//! A fixed number of slots with a limit per account.
//! Taking a slot never waits: a caller without one refuses its request.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

pub(crate) struct AccountSlots<const TOTAL: usize, const PER_ACCOUNT: usize> {
    pub(super) owners: Mutex<[Option<i64>; TOTAL]>,
}

/// A blocking job may outlive its request. The last holder frees the slot.
pub(crate) struct AccountPermit<const TOTAL: usize, const PER_ACCOUNT: usize> {
    slots: Arc<AccountSlots<TOTAL, PER_ACCOUNT>>,
    index: usize,
}

impl<const TOTAL: usize, const PER_ACCOUNT: usize> Default for AccountSlots<TOTAL, PER_ACCOUNT> {
    fn default() -> Self {
        Self {
            owners: Mutex::new([None; TOTAL]),
        }
    }
}

impl<const TOTAL: usize, const PER_ACCOUNT: usize> AccountSlots<TOTAL, PER_ACCOUNT> {
    // Each change is a single slot assignment. The other owners remain valid
    // after a panic and their permits must still be able to release them.
    fn lock_owners(&self) -> MutexGuard<'_, [Option<i64>; TOTAL]> {
        self.owners.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn try_acquire(
        self: &Arc<Self>,
        account: i64,
    ) -> Option<Arc<AccountPermit<TOTAL, PER_ACCOUNT>>> {
        let mut owners = self.lock_owners();
        if owners.iter().filter(|&&id| id == Some(account)).count() >= PER_ACCOUNT {
            return None;
        }
        let index = owners.iter().position(Option::is_none)?;
        owners[index] = Some(account);
        Some(Arc::new(AccountPermit {
            slots: Arc::clone(self),
            index,
        }))
    }
}

impl<const TOTAL: usize, const PER_ACCOUNT: usize> Drop for AccountPermit<TOTAL, PER_ACCOUNT> {
    fn drop(&mut self) {
        self.slots.lock_owners()[self.index] = None;
    }
}
