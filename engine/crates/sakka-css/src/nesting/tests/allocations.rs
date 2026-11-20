//! Counts the bytes each thread of this test binary allocates, so a test can
//! tell work that copies its input from work that only reads it. The count is
//! the same on a fast machine and on a slow or busy one, where timings are not.
//!
//! Every call goes on to the system allocator unchanged.
#![allow(
    unsafe_code,
    reason = "GlobalAlloc is an unsafe trait; each method forwards its arguments"
)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

std::thread_local! {
    // Const-initialised and without a destructor, so reading it never allocates.
    static ALLOCATED: Cell<u64> = const { Cell::new(0) };
}

fn add(bytes: usize) {
    let _ = ALLOCATED.try_with(|total| total.set(total.get() + bytes as u64));
}

struct Counting;

// SAFETY: every method forwards its arguments unchanged to System, which meets
// the GlobalAlloc contract; the counter is a const thread-local without a
// destructor, so counting does not allocate, and its u64 sum cannot overflow.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        add(layout.size());
        // SAFETY: the caller upholds alloc's contract for layout.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        add(layout.size());
        // SAFETY: the caller upholds alloc_zeroed's contract for layout.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: ptr came from this allocator, which got it from System, with
        // the same layout, as the caller guarantees.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        add(new_size);
        // SAFETY: ptr came from this allocator, which got it from System, and the
        // caller upholds realloc's contract for layout and new_size.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// The bytes `work` allocates on this thread, freed or not.
pub(super) fn allocated_by(work: impl FnOnce()) -> u64 {
    let before = ALLOCATED.with(Cell::get);
    work();
    ALLOCATED.with(Cell::get) - before
}
