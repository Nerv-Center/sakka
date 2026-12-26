//! Page renders share four slots across all routes and spaces in this server.
//! Article compilation and request rate limits have separate budgets.

use crate::serve::account_slots::{AccountPermit, AccountSlots};

const TOTAL: usize = 4;
const PER_ACCOUNT: usize = 2;

pub(crate) type PreviewSlots = AccountSlots<TOTAL, PER_ACCOUNT>;
pub(crate) type PreviewPermit = AccountPermit<TOTAL, PER_ACCOUNT>;

#[cfg(test)]
mod tests;
