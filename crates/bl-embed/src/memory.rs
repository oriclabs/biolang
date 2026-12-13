//! What happens when an allocation fails.
//!
//! The engine checks memory before it takes much of it, and raises a
//! `MemoryError` (see `bl_core::memory`). It cannot check every allocation,
//! though, and Rust's answer to one that fails is to end the process: the
//! user's Python or R session, or their app, with whatever was not saved.
//!
//! So the programs that embed the engine get this allocator. It is the
//! system's, but when one of the engine's threads asks for memory and there is
//! none, the thread says so and then sleeps for ever. An allocator may not
//! unwind or return to code that expects memory, and this does neither. The
//! host, which waits on another thread, gets a `MemoryError` and goes on. The
//! session is lost, and so is the memory it holds until the process ends.

use std::alloc::{GlobalAlloc, Layout, System};

struct Guarded;

#[global_allocator]
static ALLOCATOR: Guarded = Guarded;

#[inline]
fn checked(memory: *mut u8) -> *mut u8 {
    if memory.is_null() {
        bl_core::bio_core::starved::stop();
    }
    memory
}

// SAFETY: every call goes to the system's allocator with what it was given,
// and its answer comes back, or the thread never returns.
unsafe impl GlobalAlloc for Guarded {
    #[inline]
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        checked(System.alloc(layout))
    }

    #[inline]
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        checked(System.alloc_zeroed(layout))
    }

    #[inline]
    unsafe fn realloc(&self, memory: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        checked(System.realloc(memory, layout, size))
    }

    #[inline]
    unsafe fn dealloc(&self, memory: *mut u8, layout: Layout) {
        System.dealloc(memory, layout)
    }
}
