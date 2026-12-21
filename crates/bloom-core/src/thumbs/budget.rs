// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Bounds the memory that concurrent decodes use (NFR-5): each decode reserves its estimated
//! bytes before it allocates, and waits while the budget is spent.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};

/// What all decodes running at once may use. An image needing more runs on its own.
pub const DECODE_BUDGET: u64 = 32 * 1024 * 1024;

pub struct Budget {
    limit: u64,
    used: Mutex<u64>,
    freed: Condvar,
    /// The most that was ever reserved at once, for tests of the bound.
    peak: AtomicU64,
}

/// Reserved bytes, given back on drop.
pub struct Reservation<'a> {
    budget: &'a Budget,
    bytes: u64,
}

impl Budget {
    pub const fn new(limit: u64) -> Self {
        Self {
            limit,
            used: Mutex::new(0),
            freed: Condvar::new(),
            peak: AtomicU64::new(0),
        }
    }

    /// The most bytes that were reserved at the same time since the start.
    pub fn peak(&self) -> u64 {
        self.peak.load(Ordering::Relaxed)
    }

    /// Waits until `bytes` fit. A request over the whole limit is let in once nothing else is
    /// running, so it can't wait for ever.
    pub fn reserve(&self, bytes: u64) -> Reservation<'_> {
        let bytes = bytes.min(self.limit);
        // The count is always consistent, so a poisoned lock is still usable.
        let used = self.used.lock().unwrap_or_else(PoisonError::into_inner);
        let mut used = self
            .freed
            .wait_while(used, |used| *used + bytes > self.limit)
            .unwrap_or_else(PoisonError::into_inner);
        *used += bytes;
        self.peak.fetch_max(*used, Ordering::Relaxed);
        Reservation {
            budget: self,
            bytes,
        }
    }
}

impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        let mut used = self
            .budget
            .used
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *used -= self.bytes;
        self.budget.freed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;

    /// Runs one thread per size and returns the most bytes reserved at once.
    fn peak(budget: &Budget, sizes: &[u64]) -> u64 {
        let (now, most) = (AtomicU64::new(0), AtomicU64::new(0));
        std::thread::scope(|scope| {
            for &size in sizes {
                let (now, most) = (&now, &most);
                scope.spawn(move || {
                    let _held = budget.reserve(size);
                    let held = size.min(budget.limit);
                    most.fetch_max(
                        now.fetch_add(held, Ordering::SeqCst) + held,
                        Ordering::SeqCst,
                    );
                    std::thread::sleep(Duration::from_millis(20));
                    now.fetch_sub(held, Ordering::SeqCst);
                });
            }
        });
        most.into_inner()
    }

    #[test]
    fn nfr5_decodes_never_reserve_more_than_the_budget() {
        let budget = Budget::new(100);
        assert!(peak(&budget, &[40; 8]) <= 100);
        assert!(peak(&budget, &[70, 70, 30, 30, 1, 100]) <= 100);
    }

    #[test]
    fn nfr5_an_image_over_the_budget_runs_alone() {
        let budget = Budget::new(100);
        assert_eq!(peak(&budget, &[500, 500, 500]), 100);
        // Nothing stays reserved afterwards.
        assert_eq!(peak(&budget, &[100]), 100);
    }
}
