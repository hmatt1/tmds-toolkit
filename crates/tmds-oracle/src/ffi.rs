//! The only module with `unsafe`: calls into the host-compiled game code (`build.rs`, `cpp/vfs_index_harness.cpp`).
//!
//! Every function here is safe to call given the preconditions its caller (`vfs_index.rs`) has checked; they are
//! stated on each function. Without the `tmds_oracle_game` cfg this module has no functions and the safe layer
//! returns `OracleError::NotBuilt`.
#![allow(unsafe_code)]

#[cfg(tmds_oracle_game)]
mod imp {
    use std::ffi::{CStr, c_char, c_int, c_longlong, c_uint};
    use std::ptr::NonNull;

    /// The game's `PackedFileIndex`, opaque on this side.
    #[repr(C)]
    pub struct RawIndex {
        _private: [u8; 0],
    }

    unsafe extern "C" {
        fn tmds_oracle_vfs_dat_counts(
            dat: *const c_char,
            len: usize,
            entry_count: *mut c_int,
            word_count: *mut c_int,
            names_size: *mut c_int,
        ) -> c_int;
        fn tmds_oracle_index_load(
            bin: *const u8,
            len: usize,
            entry_count: c_int,
            word_count: c_int,
            names_size: c_int,
        ) -> *mut RawIndex;
        fn tmds_oracle_index_find(index: *mut RawIndex, path: *const c_char) -> c_longlong;
        fn tmds_oracle_index_word(index: *mut RawIndex, i: c_uint) -> c_uint;
        fn tmds_oracle_index_free(index: *mut RawIndex);
        fn tmds_oracle_normalize_path(path: *mut c_char);
    }

    /// The game's `normalizePath`, in place on a NUL-terminated buffer.
    ///
    /// Precondition: `path` ends with its only NUL byte (the caller builds it from a `CString`).
    pub fn normalize_path(path: &mut [u8]) {
        debug_assert_eq!(
            path.iter().position(|&b| b == 0).map(|i| i + 1),
            Some(path.len())
        );
        // SAFETY: `path` is a live, writable buffer whose last byte is its first NUL, so the game's strlen stops
        // inside it and the loop writes only bytes before the NUL.
        unsafe { tmds_oracle_normalize_path(path.as_mut_ptr().cast()) }
    }

    /// sscanf's result and the three counts, as `FileSystem::openZip` parses `vfs.dat`.
    pub fn vfs_dat_counts(dat: &[u8]) -> (i32, [i32; 3]) {
        let mut counts = [0 as c_int; 3];
        let [e, w, n] = &mut counts;
        // SAFETY: the glue copies at most min(len, 0x80) bytes from `dat` into its own zeroed buffer and writes
        // the three ints through the pointers, which point at live locals.
        let fields = unsafe { tmds_oracle_vfs_dat_counts(dat.as_ptr().cast(), dat.len(), e, w, n) };
        (fields, counts)
    }

    /// Owns a game `PackedFileIndex` allocated by the glue.
    pub struct Index(NonNull<RawIndex>);

    impl Index {
        /// Loads an index from `vfs.bin` bytes.
        ///
        /// Precondition (checked by `validate_vfs_index`): the counts are in range, `bin` has exactly the bytes
        /// they describe, and every entry `find` can reach has in-bounds links and a NUL-terminated name.
        pub fn load(bin: &[u8], counts: [i32; 3]) -> Option<Self> {
            let [e, w, n] = counts;
            // SAFETY: the glue reads at most `bin.len()` bytes from `bin` and allocates arrays sized from the
            // validated (small, non-negative) counts.
            let raw = unsafe { tmds_oracle_index_load(bin.as_ptr(), bin.len(), e, w, n) };
            NonNull::new(raw).map(Self)
        }

        /// The game's `find(path)`: the index of the returned word in `entryWords`, or `None` for null.
        pub fn find(&self, path: &CStr) -> Option<u32> {
            // SAFETY: `self.0` is a live index; `path` is NUL-terminated and shorter than find's 0x200-byte buffer
            // (checked by the caller); the index was validated so find's walk stays in bounds and terminates.
            let i = unsafe { tmds_oracle_index_find(self.0.as_ptr(), path.as_ptr()) };
            u32::try_from(i).ok()
        }

        /// `entryWords[i]`. Precondition: `i` is below the word count from `vfs.dat`.
        pub fn word(&self, i: u32) -> u32 {
            // SAFETY: `self.0` is a live index and the caller checked `i` against the filled part of the table.
            unsafe { tmds_oracle_index_word(self.0.as_ptr(), i) }
        }
    }

    impl Drop for Index {
        fn drop(&mut self) {
            // SAFETY: `self.0` came from tmds_oracle_index_load and is freed exactly once.
            unsafe { tmds_oracle_index_free(self.0.as_ptr()) }
        }
    }
}

#[cfg(tmds_oracle_game)]
pub use imp::*;
