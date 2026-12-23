//! Memory that has the same address for the CPU and the GPU (CUDA's managed memory). A `World` cloned into it can be used by a
//! kernel as it is: its `Arc`s and `Vec`s point to places that exist on both sides, so nothing has to be flattened or translated.
//!
//! On Windows the CPU must not touch managed memory while a kernel runs, so the CPU's reference has its own worlds in ordinary memory.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use cuda_core::sys;

/// The system's allocator, but inside [`place`] one that takes from the shared block and never gives back.
pub struct Shared;

static BASE: AtomicUsize = AtomicUsize::new(0);
static END: AtomicUsize = AtomicUsize::new(0);
static NEXT: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static PLACING: Cell<bool> = const { Cell::new(false) };
}

fn is_shared(p: *mut u8) -> bool {
    (BASE.load(Relaxed)..END.load(Relaxed)).contains(&(p as usize))
}

// SAFETY: pieces of the block do not overlap and are never used again; all else is the system's.
unsafe impl GlobalAlloc for Shared {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if !PLACING.get() {
            return unsafe { System.alloc(layout) };
        }
        let mut at = 0;
        let claimed = NEXT.try_update(Relaxed, Relaxed, |next| {
            at = next.next_multiple_of(layout.align());
            let end = at + layout.size();
            (end <= END.load(Relaxed)).then_some(end)
        });
        if claimed.is_ok() {
            at as *mut u8
        } else {
            std::ptr::null_mut()
        }
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        if !is_shared(p) {
            unsafe { System.dealloc(p, layout) }
        }
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if !PLACING.get() && !is_shared(p) {
            return unsafe { System.realloc(p, layout, size) };
        }
        unsafe {
            let new = self.alloc(Layout::from_size_align_unchecked(size, layout.align()));
            if !new.is_null() {
                std::ptr::copy_nonoverlapping(p, new, size.min(layout.size()));
                self.dealloc(p, layout);
            }
            new
        }
    }
}

/// Gets the block. Once, with the CUDA context current.
pub fn reserve(bytes: usize) {
    assert_eq!(BASE.load(Relaxed), 0, "one block is enough");
    let mut p = 0;
    // SAFETY: a plain call of the driver.
    let r = unsafe {
        sys::cuMemAllocManaged(
            &mut p,
            bytes,
            sys::CUmemAttach_flags_enum_CU_MEM_ATTACH_GLOBAL as _,
        )
    };
    assert_eq!(r, 0, "no {bytes} bytes of managed memory");
    BASE.store(p as usize, Relaxed);
    NEXT.store(p as usize, Relaxed);
    END.store(p as usize + bytes, Relaxed);
}

/// Gives the block back; nothing in it may be used any more. Never leave this to the end of the process: Windows then takes about
/// 8 seconds for every 64 MB (driver 610.88).
pub fn release() {
    let base = BASE.swap(0, Relaxed);
    END.store(0, Relaxed);
    if base != 0 {
        // SAFETY: the block of `reserve`.
        assert_eq!(unsafe { sys::cuMemFree_v2(base as u64) }, 0);
    }
}
/// Everything `make` allocates lies in the block. Not while a kernel runs.
pub fn place<T>(make: impl FnOnce() -> T) -> T {
    PLACING.set(true);
    let made = make();
    PLACING.set(false);
    made
}

#[allow(dead_code)]
pub fn used() -> usize {
    NEXT.load(Relaxed) - BASE.load(Relaxed)
}
