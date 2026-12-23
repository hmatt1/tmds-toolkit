//! A value with everything it points to (`Arc`s, `Vec`s) as one block of bytes for the GPU's memory, whose inner addresses are right
//! *there*. So a kernel uses a `World` as it is, and nothing has to be flattened by hand.
//!
//! The value is made twice, each time in another block of ordinary memory. A word that is the same in both is a number; one that differs by
//! exactly the distance of the blocks is an address, and is moved to where the block will lie. Bytes that differ otherwise lie in the gaps
//! between fields, which Rust leaves as they were: nobody reads them, and they become 0.
//!
//! There is no managed memory: Windows took up to 110 s to clear it away when a program ended without giving it back.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Mutex;

/// The system's allocator, but inside [`image`] one that takes from the block and never gives back.
pub struct Placing;

/// Addresses in a block are multiples of this, wherever it lies; no type here needs more.
const ALIGNED: usize = 64;

#[derive(Clone, Copy)]
struct Block {
    base: usize,
    size: usize,
    next: usize,
}

thread_local! {
    static BLOCK: Cell<Option<Block>> = const { Cell::new(None) };
}
/// Where blocks are or were: what lies there is not the system's to take back.
static PLACES: Mutex<()> = Mutex::new(());

// SAFETY: pieces of a block do not overlap and are never used again; all else is the system's. What lies in a block is given back only
// while the block is this thread's, because `image` forgets the value.
unsafe impl GlobalAlloc for Placing {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let Some(mut b) = BLOCK.get() else {
            return unsafe { System.alloc(layout) };
        };
        let at = b.next.next_multiple_of(layout.align());
        if layout.align() > ALIGNED || at + layout.size() > b.size {
            return std::ptr::null_mut();
        }
        b.next = at + layout.size();
        BLOCK.set(Some(b));
        (b.base + at) as *mut u8
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        let mine = |b: Block| (b.base..b.base + b.size).contains(&(p as usize));
        if !BLOCK.get().is_some_and(mine) {
            unsafe { System.dealloc(p, layout) }
        }
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if BLOCK.get().is_none() {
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

/// Zeros, aligned.
struct Room {
    p: *mut u8,
    layout: Layout,
}

impl Room {
    fn new(size: usize) -> Self {
        let layout = Layout::from_size_align(size, ALIGNED).unwrap();
        // SAFETY: the size is not 0.
        let p = unsafe { System.alloc_zeroed(layout) };
        assert!(!p.is_null(), "no memory for a block of {size} bytes");
        Self { p, layout }
    }
    fn words(&self) -> &[u64] {
        // SAFETY: made of zeros, and written since.
        unsafe { std::slice::from_raw_parts(self.p.cast(), self.layout.size() / 8) }
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        // SAFETY: from `new`.
        unsafe { System.dealloc(self.p, self.layout) }
    }
}

/// Makes the value in the block; how much of it is used. The value itself is the block's first allocation.
fn place<T>(room: &Room, make: &impl Fn() -> T) -> usize {
    struct Done;
    impl Drop for Done {
        fn drop(&mut self) {
            BLOCK.set(None);
        }
    }
    let done = Done;
    BLOCK.set(Some(Block {
        base: room.p as usize,
        size: room.layout.size(),
        next: 0,
    }));
    let first = Box::into_raw(Box::<T>::new_uninit());
    // SAFETY: fresh memory for a `T`. It is never dropped.
    unsafe { (*first).write(make()) };
    let used = BLOCK.get().map_or(0, |b| b.next);
    drop(done);
    assert_eq!(first as usize, room.p as usize);
    used
}

/// The bytes of a block that begins with what `make` gives, for a place in the GPU's memory that begins at `at(bytes)`, a multiple of 64.
/// `make` must do the same each time; `most` is more than it can need.
pub fn image<T, E>(
    most: usize,
    make: impl Fn() -> T,
    at: impl FnOnce(usize) -> Result<u64, E>,
) -> Result<Vec<u64>, E> {
    let _one = PLACES.lock().unwrap();
    let size = place(&Room::new(most), &make).next_multiple_of(ALIGNED);
    let (a, b) = (Room::new(size), Room::new(size));
    assert_eq!(place(&a, &make), place(&b, &make), "made differently");
    let there = at(size)?;
    assert_eq!(there % ALIGNED as u64, 0, "the place is not aligned");
    let (from_a, from_b) = (a.p as u64, b.p as u64);
    let words = a.words().iter().zip(b.words());
    Ok(words
        .map(|(&x, &y)| {
            if x == y {
                return x;
            }
            let inside = x.wrapping_sub(from_a);
            if inside <= size as u64 && inside == y.wrapping_sub(from_b) {
                return there + inside;
            }
            let (x, y) = (x.to_le_bytes(), y.to_le_bytes());
            u64::from_le_bytes(std::array::from_fn(|k| if x[k] == y[k] { x[k] } else { 0 }))
        })
        .collect())
}
