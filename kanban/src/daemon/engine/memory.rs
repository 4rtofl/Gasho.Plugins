// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! How much memory the part holds: the engine stops a board plugin that takes too much (js.rs), before the host stops
//! the whole part. The component's own memory (`memory.size`) does not tell: it never becomes smaller.

use std::alloc::{GlobalAlloc, Layout, System};

struct Counted;

#[global_allocator]
static ALL: Counted = Counted;

// SAFETY: every call goes to the system's allocator as it came; only sizes are added up beside it.
unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count::add(layout.size() as isize);
        // SAFETY: as the caller promises.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count::add(layout.size() as isize);
        // SAFETY: as the caller promises.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        count::add(-(layout.size() as isize));
        // SAFETY: as the caller promises.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count::add(size as isize - layout.size() as isize);
        // SAFETY: as the caller promises.
        unsafe { System.realloc(ptr, layout, size) }
    }
}

#[cfg(target_family = "wasm")]
mod count {
    use std::sync::atomic::{AtomicIsize, Ordering};

    static USED: AtomicIsize = AtomicIsize::new(0);

    pub fn add(size: isize) {
        USED.fetch_add(size, Ordering::Relaxed);
    }

    pub fn used() -> isize {
        USED.load(Ordering::Relaxed)
    }
}

/// The tests run beside each other: each counts its own.
#[cfg(not(target_family = "wasm"))]
mod count {
    use std::cell::Cell;

    thread_local! {
        static USED: Cell<isize> = const { Cell::new(0) };
    }

    pub fn add(size: isize) {
        USED.with(|used| used.set(used.get().wrapping_add(size)));
    }

    pub fn used() -> isize {
        USED.with(Cell::get)
    }
}

/// In bytes.
pub fn used() -> usize {
    usize::try_from(count::used()).unwrap_or(0)
}
