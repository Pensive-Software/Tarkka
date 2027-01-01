//! Ends the helper once it takes more memory than it may. Tarkka itself has no limit.

#![expect(
    unsafe_code,
    reason = "only an allocator sees how much memory a library takes, on every system"
)]

use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicIsize, Ordering::Relaxed},
};

use crate::helper::end;

const NO_LIMIT: isize = isize::MAX;

static LIMIT: AtomicIsize = AtomicIsize::new(NO_LIMIT);
/// Since the limit was set, so it's negative once more was freed than taken.
static TAKEN: AtomicIsize = AtomicIsize::new(0);

/// Lets the process take `most` bytes more than it has now.
pub(crate) fn limit(most: isize) {
    LIMIT.store(most, Relaxed);
}

fn take(bytes: usize) {
    let limit = LIMIT.load(Relaxed);
    if limit == NO_LIMIT {
        return;
    }
    // A layout is never larger than an `isize`.
    let bytes = bytes as isize;
    if bytes > limit || TAKEN.fetch_add(bytes, Relaxed) + bytes > limit {
        end();
    }
}

fn free(bytes: usize) {
    if LIMIT.load(Relaxed) != NO_LIMIT {
        TAKEN.fetch_sub(bytes as isize, Relaxed);
    }
}

struct Limited;

#[global_allocator]
static ALLOCATOR: Limited = Limited;

// SAFETY: each call goes to the system's allocator as it is.
unsafe impl GlobalAlloc for Limited {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        take(layout.size());
        // SAFETY: the caller keeps to the same contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        take(layout.size());
        // SAFETY: as above.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        free(layout.size());
        // SAFETY: as above.
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        take(size);
        free(layout.size());
        // SAFETY: as above.
        unsafe { System.realloc(pointer, layout, size) }
    }
}
