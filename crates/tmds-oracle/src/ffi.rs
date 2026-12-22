//! The only module with `unsafe`: calls into the host-compiled game code that `build.rs` builds, through our glue:
//! - library `tmds_oracle_game` (C++): `cpp/vfs_index_harness.cpp` (`PackedFileIndex`), `cpp/normalize_path_harness.cpp`
//!   (`normalizePath`); safe layer `vfs_index.rs`;
//! - library `tmds_oracle_lua` (C): `cpp/lua_harness.c`, `cpp/lua_alloc.c`, `cpp/nitro_fx.c` (the FX shims, also
//!   used by g3d's divider calls); safe layer `lua.rs` (`lua::fx_shims` for the FX functions);
//! - library `tmds_oracle_g3d` (C): `cpp/g3d_harness.c`, `cpp/g3d_shim.c`; safe layer `g3d.rs` (which also gets
//!   the byte views of its aligned buffers, `words_as_bytes*`, from here).
//!
//! Every function here is safe to call given the preconditions its caller (`vfs_index.rs`, `lua.rs`, `g3d.rs`) has
//! checked; they are stated on each function (for g3d, once above the g3d functions and per function). Without the
//! `tmds_oracle_game` cfg this module has no functions and the safe layer returns `OracleError::NotBuilt`.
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
        fn tmds_oracle_lua_run(
            chunk: *const u8,
            len: usize,
            memory_limit: usize,
            res: *mut RawLuaResult,
        ) -> c_int;
        fn tmds_oracle_lua_free(p: *mut u8);
        fn tmds_oracle_fx_sin_cos_table() -> *const i16;
        #[link_name = "FX_Div"]
        fn shim_fx_div(numer: c_int, denom: c_int) -> c_int;
        #[link_name = "FX_Inv"]
        fn shim_fx_inv(denom: c_int) -> c_int;
        #[link_name = "FX_Sqrt"]
        fn shim_fx_sqrt(x: c_int) -> c_int;
        #[link_name = "FX_ModS32"]
        fn shim_fx_mod_s32(a: c_int, b: c_int) -> c_int;
        fn tmds_g3d_dict_count(file: *const u8, kind: c_int, mdl: c_uint) -> c_int;
        fn tmds_g3d_dict_entry(
            file: *const u8,
            kind: c_int,
            mdl: c_uint,
            idx: c_uint,
            name: *mut u8,
            data_word: *mut u32,
        );
        fn tmds_g3d_find(
            file: *const u8,
            kind: c_int,
            mdl: c_uint,
            name: *const u8,
            out: *mut G3dRawFind,
        );
        fn tmds_g3d_model_info(file: *const u8, mdl: c_uint, out: *mut G3dRawMdlInfo);
        fn tmds_g3d_material(file: *const u8, mdl: c_uint, idx: c_uint, out: *mut G3dRawMat);
        fn tmds_g3d_bind(mdl_file: *mut u8, mdl: c_uint, tex_file: *const u8) -> c_int;
        fn tmds_g3d_pltt_required_size(file: *const u8) -> c_longlong;
        fn tmds_g3d_nodedescs(
            file: *const u8,
            mdl: c_uint,
            cmds: *const u8,
            offsets: *const u32,
            n: c_uint,
            out: *mut G3dRawJnt,
        ) -> c_int;
        fn tmds_g3d_send_tex_srt_maya(input: *const G3dRawMatAnm, out: *mut G3dRawOp) -> c_int;
    }

    /// `TmdsG3dFind` in `cpp/g3d_harness.c`.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct G3dRawFind {
        pub typed: i32,
        pub dict_idx: i32,
        pub data_idx: i32,
        pub data_word: u32,
    }

    /// `TmdsG3dMdlInfo` in `cpp/g3d_harness.c`.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct G3dRawMdlInfo {
        pub sbc_type: u32,
        pub scaling_rule: u32,
        pub tex_mtx_mode: u32,
        pub num_node: u32,
        pub num_mat: u32,
        pub num_shp: u32,
        pub first_unused_mtx_stack_id: u32,
        pub pos_scale: i32,
        pub inv_pos_scale: i32,
        pub num_vertex: u32,
        pub num_polygon: u32,
        pub num_triangle: u32,
        pub num_quad: u32,
        pub box_: [i32; 6],
        pub box_pos_scale: i32,
        pub box_inv_pos_scale: i32,
        pub ofs_sbc: u32,
        pub ofs_mat: u32,
        pub ofs_shp: u32,
        pub ofs_evp_mtx: u32,
        pub size: u32,
    }

    /// `TmdsG3dMat` in `cpp/g3d_harness.c`.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct G3dRawMat {
        pub diff: u32,
        pub amb: u32,
        pub spec: u32,
        pub emi: u32,
        pub light: u32,
        pub polygon_mode: u32,
        pub cull_mode: u32,
        pub polygon_id: u32,
        pub alpha: u32,
        pub fog: u32,
        pub depth_test_cond: u32,
        pub one_dot: u32,
        pub far_clip: u32,
        pub xl_depth_update: u32,
        pub item_tag: u32,
        pub size: u32,
        pub diff_amb: u32,
        pub spec_emi: u32,
        pub poly_attr: u32,
        pub poly_attr_mask: u32,
        pub tex_image_param: u32,
        pub tex_image_param_mask: u32,
        pub tex_pltt_base: u32,
        pub flag: u32,
        pub orig_width: u32,
        pub orig_height: u32,
        pub mag_w: i32,
        pub mag_h: i32,
    }

    /// `TmdsG3dOp` in `cpp/g3d_harness.c`.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct G3dRawOp {
        pub op: u32,
        pub num: u32,
        pub params: [u32; 32],
    }

    /// `TmdsG3dJnt` in `cpp/g3d_harness.c`.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct G3dRawJnt {
        pub flag: u32,
        pub scale: [i32; 3],
        pub scale_ex0: [i32; 3],
        pub scale_ex1: [i32; 3],
        pub rot: [i32; 9],
        pub trans: [i32; 3],
        pub cmd_len: u32,
        pub op_count: u32,
        pub overflow: u32,
        pub ops: [G3dRawOp; 8],
    }

    /// `TmdsG3dMatAnm` in `cpp/g3d_harness.c`.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct G3dRawMatAnm {
        pub flag: u32,
        pub scale_s: i32,
        pub scale_t: i32,
        pub sin_r: i32,
        pub cos_r: i32,
        pub trans_s: i32,
        pub trans_t: i32,
        pub orig_width: u32,
        pub orig_height: u32,
        pub mag_w: i32,
        pub mag_h: i32,
    }

    // g3d. Common precondition for every function taking `file` (checked by `g3d::G3dFile::new`, which owns the
    // buffer): `file` is a 4-byte-aligned buffer of a model file in which every structure g3d's accessors reach
    // from the header (blocks, dictionaries with their tree, entries and names, models, node data, material data,
    // binding lists, TEX0 header and dictionaries) lies inside the buffer, and every index passed is below its
    // dictionary's entry count. The callers also hold `g3d::LOCK`: the recorder, the draw state and the divider
    // shim are process-global in the glue.

    /// The bytes of a `u32` buffer (for the 4-byte-aligned file copies `g3d::G3dFile` hands to the glue).
    pub fn words_as_bytes(words: &[u32]) -> &[u8] {
        // SAFETY: `u32` has no padding and any byte pattern is a valid `u8`; the view covers exactly the slice's
        // memory and borrows it immutably for its lifetime.
        unsafe {
            std::slice::from_raw_parts(words.as_ptr().cast::<u8>(), std::mem::size_of_val(words))
        }
    }

    /// The mutable bytes of a `u32` buffer; every byte pattern written through it is a valid `u32`.
    pub fn words_as_bytes_mut(words: &mut [u32]) -> &mut [u8] {
        // SAFETY: as `words_as_bytes`; the view borrows the slice mutably, so it is the only access.
        unsafe {
            std::slice::from_raw_parts_mut(
                words.as_mut_ptr().cast::<u8>(),
                std::mem::size_of_val(words),
            )
        }
    }

    /// Entry count of dictionary `kind` of model `mdl`, `None` when the file has no such dictionary (no TEX0).
    pub fn g3d_dict_count(file: &[u8], kind: i32, mdl: u32) -> Option<usize> {
        // SAFETY: common precondition; the glue only follows g3d accessors to the dictionary header.
        let n = unsafe { tmds_g3d_dict_count(file.as_ptr(), kind, mdl) };
        usize::try_from(n).ok()
    }

    /// Entry `idx`'s name and first data word.
    pub fn g3d_dict_entry(file: &[u8], kind: i32, mdl: u32, idx: u32) -> ([u8; 16], u32) {
        let mut name = [0u8; 16];
        let mut word = 0u32;
        // SAFETY: common precondition (idx below the entry count); `name` has 16 writable bytes, `word` is a live
        // u32.
        unsafe { tmds_g3d_dict_entry(file.as_ptr(), kind, mdl, idx, name.as_mut_ptr(), &mut word) };
        (name, word)
    }

    /// The g3d lookups of `name` in dictionary `kind` of model `mdl` (which exists).
    pub fn g3d_find(file: &[u8], kind: i32, mdl: u32, name: &[u8; 16]) -> G3dRawFind {
        let mut out = G3dRawFind::default();
        // SAFETY: common precondition; `name` is 16 readable bytes; `out` is a live struct of the glue's layout.
        unsafe { tmds_g3d_find(file.as_ptr(), kind, mdl, name.as_ptr(), &mut out) };
        out
    }

    pub fn g3d_model_info(file: &[u8], mdl: u32) -> G3dRawMdlInfo {
        let mut out = G3dRawMdlInfo::default();
        // SAFETY: common precondition; `out` is a live struct of the glue's layout.
        unsafe { tmds_g3d_model_info(file.as_ptr(), mdl, &mut out) };
        out
    }

    pub fn g3d_material(file: &[u8], mdl: u32, idx: u32) -> G3dRawMat {
        let mut out = G3dRawMat::default();
        // SAFETY: common precondition (idx below the material count); `out` is a live struct.
        unsafe { tmds_g3d_material(file.as_ptr(), mdl, idx, &mut out) };
        out
    }

    /// `NNS_G3dBindMdlTex` + `NNS_G3dBindMdlPltt` of model `mdl` of `mdl_file` (modified in place) with
    /// `tex_file`'s TEX0: -1 when `tex_file` has none, else bit 0 / bit 1 = the two results.
    ///
    /// Additional precondition (checked by `G3dFile::new`, the overlap part of the gate): in `mdl_file`, the bytes
    /// the bind writes (each material's `texImageParam`, `texPlttBase`, `magW`, `magH`; each binding entry's `flag`
    /// byte) overlap none of the bytes g3d navigates by (file header, block table, block headers, every
    /// dictionary's header, tree, entry header, data and names, the binding entries' `offset`/`numIdx`, model
    /// headers, node data, material block headers, binding index lists, the TEX0 header). So the bind cannot change
    /// an offset, count or index it or any later call follows, and the common precondition still holds after it.
    pub fn g3d_bind(mdl_file: &mut [u8], mdl: u32, tex_file: &[u8]) -> i32 {
        // SAFETY: common precondition for both files (distinct buffers: `&mut` and `&`, so the writes cannot reach
        // `tex_file`); the bind writes only material fields and binding flags that the gate checked are inside
        // `mdl_file` (material indices of the binding lists below the material count) and, by the additional
        // precondition, outside everything g3d reads to find its way, during this call and later ones.
        unsafe { tmds_g3d_bind(mdl_file.as_mut_ptr(), mdl, tex_file.as_ptr()) }
    }

    /// `NNS_G3dPlttGetRequiredSize` of the file's TEX0, `None` without one.
    pub fn g3d_pltt_required_size(file: &[u8]) -> Option<u32> {
        // SAFETY: common precondition (the TEX0 header is inside the buffer).
        let r = unsafe { tmds_g3d_pltt_required_size(file.as_ptr()) };
        u32::try_from(r).ok()
    }

    /// The game's NODEDESC on the commands at `cmds[offsets[i]..]`. `None` when the model's scaling rule has no
    /// joint function in the game's tables.
    ///
    /// Additional precondition (checked by `G3dFile::node_descs`): each command has at least 6 readable bytes,
    /// is a NODEDESC whose node index is below the node count, and whose node and parent indices are below 64
    /// (`NNS_G3D_SIZE_JNT_MAX`, the scale cache's size).
    pub fn g3d_nodedescs(
        file: &[u8],
        mdl: u32,
        cmds: &[u8],
        offsets: &[u32],
    ) -> Option<Vec<G3dRawJnt>> {
        let mut out = vec![G3dRawJnt::default(); offsets.len()];
        let n = c_uint::try_from(offsets.len()).ok()?;
        // SAFETY: common precondition and the one above; `out` has one live element per offset.
        let r = unsafe {
            tmds_g3d_nodedescs(
                file.as_ptr(),
                mdl,
                cmds.as_ptr(),
                offsets.as_ptr(),
                n,
                out.as_mut_ptr(),
            )
        };
        (r == 0).then_some(out)
    }

    /// `NNSi_G3dSendTexSRTMaya` on `input`; `None` if it did not send exactly one command.
    pub fn g3d_send_tex_srt_maya(input: &G3dRawMatAnm) -> Option<G3dRawOp> {
        let mut out = G3dRawOp::default();
        // SAFETY: plain values in, one struct out; the function reads only `input` (its divisions by a zero size
        // go to the divider shim, which is defined for every operand). The caller holds the lock.
        let r = unsafe { tmds_g3d_send_tex_srt_maya(input, &mut out) };
        (r == 0).then_some(out)
    }

    /// `TmdsLuaResult` in `cpp/lua_harness.c`.
    #[repr(C)]
    pub struct RawLuaResult {
        stage: c_int,
        status: c_int,
        message: [c_char; 256],
        out: *mut u8,
        out_len: usize,
        peak_memory: usize,
    }

    /// What `tmds_oracle_lua_run` reported, with the output copied into Rust memory.
    pub struct LuaRun {
        /// 0 = done; 1 = opening the state / snapshot; 2 = `luaL_loadbuffer`; 3 = `lua_pcall`; 4 = the walk.
        pub stage: i32,
        /// The Lua status code of the failing call (`LUA_ERRRUN` 1, `LUA_ERRSYNTAX` 3, `LUA_ERRMEM` 4, ...).
        pub status: i32,
        /// The error message (lossy UTF-8; at most 255 bytes).
        pub message: String,
        /// The walk's output (`stage == 0` only).
        pub out: Vec<u8>,
        /// The most memory the Lua state held at once, in bytes.
        pub peak_memory: usize,
    }

    /// Runs a chunk in the game's Lua and walks the globals it set (see `cpp/lua_harness.c`).
    ///
    /// Precondition (checked by `lua::inspect`): the chunk cannot make the game's code run unbounded, call a
    /// function, or read out of bounds; and no other thread is in this function (the caller holds a lock: the
    /// glue's allocator budget and `lmathlib.c`'s statics are process-global).
    pub fn lua_run(chunk: &[u8], memory_limit: usize) -> LuaRun {
        let mut raw = RawLuaResult {
            stage: 0,
            status: 0,
            message: [0; 256],
            out: std::ptr::null_mut(),
            out_len: 0,
            peak_memory: 0,
        };
        // SAFETY: `chunk` is a live slice read for `chunk.len()` bytes only; `raw` is a live, writable result the
        // glue fills (its message is NUL-terminated within 256 bytes, `out` is malloc'd or null). The caller
        // upholds the gate and lock preconditions above.
        unsafe { tmds_oracle_lua_run(chunk.as_ptr(), chunk.len(), memory_limit, &mut raw) };
        let message = {
            let bytes: Vec<u8> = raw
                .message
                .iter()
                .take_while(|&&c| c != 0)
                .map(|&c| c as u8)
                .collect();
            String::from_utf8_lossy(&bytes).into_owned()
        };
        let out = if raw.out.is_null() {
            Vec::new()
        } else {
            // SAFETY: on success the glue sets `out` to a malloc'd buffer of `out_len` initialised bytes, owned by
            // us from here; it is copied and then freed exactly once with the glue's matching free.
            let copy = unsafe { std::slice::from_raw_parts(raw.out, raw.out_len) }.to_vec();
            unsafe { tmds_oracle_lua_free(raw.out) };
            copy
        };
        LuaRun {
            stage: raw.stage,
            status: raw.status,
            message,
            out,
            peak_memory: raw.peak_memory,
        }
    }

    /// The shim's `FX_SinCosTable_` (`cpp/nitro_fx.c`): 4096 pairs `{sin, cos}`.
    pub fn fx_sin_cos_table() -> &'static [i16] {
        // SAFETY: the glue returns the address of a `const short[8192]` with static storage duration that is
        // never written.
        unsafe { std::slice::from_raw_parts(tmds_oracle_fx_sin_cos_table(), 4096 * 2) }
    }

    /// The shims of `cpp/nitro_fx.c`: total functions of their `int` arguments (no precondition).
    pub fn fx_div(numer: i32, denom: i32) -> i32 {
        // SAFETY: pure arithmetic on two ints, defined for every input (division by zero and overflow are
        // special-cased in the shim).
        unsafe { shim_fx_div(numer, denom) }
    }

    pub fn fx_inv(denom: i32) -> i32 {
        // SAFETY: as fx_div.
        unsafe { shim_fx_inv(denom) }
    }

    pub fn fx_sqrt(x: i32) -> i32 {
        // SAFETY: pure arithmetic, defined for every int.
        unsafe { shim_fx_sqrt(x) }
    }

    pub fn fx_mod_s32(a: i32, b: i32) -> i32 {
        // SAFETY: as fx_div.
        unsafe { shim_fx_mod_s32(a, b) }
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
