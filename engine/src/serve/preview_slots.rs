//! Page renders share four slots across all routes and spaces in this server.
//! Article compilation and request rate limits have separate budgets.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

const TOTAL: usize = 4;
const PER_ACCOUNT: usize = 2;

#[derive(Default)]
pub(crate) struct PreviewSlots {
    owners: Mutex<[Option<i64>; TOTAL]>,
}

/// A blocking job may outlive its request. The last holder frees the slot.
pub(crate) struct PreviewPermit {
    slots: Arc<PreviewSlots>,
    index: usize,
}

impl PreviewSlots {
    // Each change is a single slot assignment. The other owners remain valid
    // after a panic and their permits must still be able to release them.
    fn lock_owners(&self) -> MutexGuard<'_, [Option<i64>; TOTAL]> {
        self.owners.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn try_acquire(self: &Arc<Self>, account: i64) -> Option<Arc<PreviewPermit>> {
        let mut owners = self.lock_owners();
        if owners.iter().filter(|&&id| id == Some(account)).count() >= PER_ACCOUNT {
            return None;
        }
        let index = owners.iter().position(Option::is_none)?;
        owners[index] = Some(account);
        Some(Arc::new(PreviewPermit {
            slots: Arc::clone(self),
            index,
        }))
    }
}

impl Drop for PreviewPermit {
    fn drop(&mut self) {
        self.slots.lock_owners()[self.index] = None;
    }
}

#[cfg(test)]
mod tests;
