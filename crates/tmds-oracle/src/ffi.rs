//! The only module with `unsafe`: calls into the host-compiled game code that `build.rs` builds, through our glue:
//! - library `tmds_oracle_game` (C++): `cpp/vfs_index_harness.cpp` (`PackedFileIndex`), `cpp/normalize_path_harness.cpp`
//!   (`normalizePath`); safe layer `vfs_index.rs`;
//! - library `tmds_oracle_lua` (C): `cpp/lua_harness.c`, `cpp/lua_alloc.c`, `cpp/nitro_fx.c` (the FX shims, also
//!   used by g3d's divider calls); safe layer `lua.rs` (`lua::fx_shims` for the FX functions);
//! - library `tmds_oracle_g3d` (C): `cpp/g3d_harness.c`, `cpp/g3d_shim.c`; safe layer `g3d.rs` (which also gets
//!   the byte views of its aligned buffers, `words_as_bytes*`, from here);
//! - library `tmds_oracle_m3` (C++): `cpp/m3_fs.cpp`, `cpp/{pieces,hzc,strings}_harness.cpp`; safe layer `m3/`;
//! - library `tmds_oracle_m4` (C++): `cpp/tracks_harness.cpp`, `cpp/tracks_math.cpp`; safe layer `tracks/`;
//! - library `tmds_oracle_m5` (C++): `cpp/cars_{harness,model,ghost,math}.cpp`; safe layer `cars/`;
//! - library `tmds_oracle_m6` (C++): `cpp/ghosts_{race,math}.cpp`, on `cars_ghost.cpp`; safe layer `ghosts/`;
//! - library `tmds_oracle_m7` (C++): `cpp/ui_{text,pictures,sound}.cpp`; safe layer `ui/`;
//! - library `tmds_oracle_m8` (C++): `cpp/saves_harness.cpp`; safe layer `saves/`.
//!
//! Every function here is safe to call given the preconditions its caller (`vfs_index.rs`, `lua.rs`, `g3d.rs`, `m3/`, `tracks/`, `cars/`,
//! `ghosts/`, `ui/`, `saves/`) has checked; they are stated on each function (for g3d, once above the g3d functions and per function). Without the
//! `tmds_oracle_game` cfg this module has no functions and the safe layer returns `OracleError::NotBuilt`.
#![allow(unsafe_code)]

#[cfg(tmds_oracle_game)]
mod imp {
    use std::ffi::{CStr, c_char, c_int, c_longlong, c_uint};
    use std::ptr::NonNull;

    use crate::saves::{CHIP_SIZE, HEADER_BYTES, TRACK_BUFFER};
    use crate::track_info::GameTrackInfo;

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
        // M3: cpp/m3_fs.cpp
        fn tmds_m3_fs_reset();
        fn tmds_m3_fs_add(path: *const c_char, data: *const u8, len: c_int) -> c_int;
        fn tmds_m3_fs_open_count() -> c_uint;
        fn tmds_m3_fs_open_path(i: c_uint, file: *mut c_int) -> *const c_char;
        fn tmds_m3_fs_read_count() -> c_uint;
        fn tmds_m3_fs_read(
            i: c_uint,
            file: *mut c_int,
            offset: *mut c_int,
            requested: *mut c_int,
            returned: *mut c_int,
        );
        // M3: cpp/pieces_harness.cpp
        fn tmds_pieces_shape_count() -> c_int;
        fn tmds_pieces_shape(
            i: c_int,
            id: *mut c_int,
            size4: *mut u8,
            grid: *mut u8,
            grid_len: *mut c_int,
        );
        fn tmds_pieces_get_shape(shape_id: c_int) -> c_int;
        fn tmds_pieces_rotate(i: c_int, rot: c_int, out: *mut u8);
        fn tmds_pieces_predicate(which: c_int, env: c_int, has_piece: c_int, id: c_int) -> c_int;
        fn tmds_pieces_offset_table(nn: c_int, out12: *mut c_int);
        fn tmds_pieces_update_transform(
            shape_id: c_int,
            rot: c_int,
            out3: *mut c_int,
            calls2: *mut c_int,
        );
        // M3: cpp/hzc_harness.cpp
        fn tmds_hzc_new() -> *mut RawMesh;
        fn tmds_hzc_free(m: *mut RawMesh);
        fn tmds_hzc_load(m: *mut RawMesh, name: *const c_char) -> c_int;
        fn tmds_hzc_info(m: *mut RawMesh, ret: c_int, out: *mut HzcRawInfo);
        fn tmds_hzc_vertices(m: *mut RawMesh) -> *const i32;
        fn tmds_hzc_triangles(m: *mut RawMesh) -> *const u16;
        fn tmds_hzc_cells(m: *mut RawMesh) -> *const u16;
        fn tmds_hzc_links(m: *mut RawMesh) -> *const u16;
        fn tmds_hzc_surfaces(m: *mut RawMesh) -> *const i16;
        fn tmds_hzc_material_name(m: *mut RawMesh, i: c_uint) -> *const c_char;
        fn tmds_hzc_material_props(m: *mut RawMesh, i: c_uint) -> *mut RawProps;
        fn tmds_hzc_props_parse(s: *const c_char) -> *mut RawProps;
        fn tmds_hzc_props_free(p: *mut RawProps);
        fn tmds_hzc_float_in_range(value: *const c_char) -> c_int;
        fn tmds_hzc_props_count(p: *mut RawProps, kind: c_int) -> c_uint;
        fn tmds_hzc_props_entry(
            p: *mut RawProps,
            kind: c_int,
            j: c_uint,
            value: *mut c_int,
        ) -> *const c_char;
        fn tmds_hzc_props_string(p: *mut RawProps, j: c_uint, len: *mut usize) -> *const c_char;
        // M3: cpp/strings_harness.cpp
        fn tmds_text_new(region: c_int) -> *mut RawText;
        fn tmds_text_free(t: *mut RawText);
        fn tmds_text_header(t: *mut RawText, out: *mut TextRawHeader);
        fn tmds_text_load(t: *mut RawText, language: c_int, part: c_int);
        fn tmds_text_unload(t: *mut RawText);
        fn tmds_text_find_id(t: *mut RawText, name: *const c_char) -> c_int;
        fn tmds_text_get_text(t: *mut RawText, id: c_int) -> *const c_char;
        fn tmds_text_name_hash(name: *const c_char) -> c_uint;
        fn tmds_text_name_equals(candidate: *const c_char, name: *const c_char) -> c_int;
        // M4: cpp/tracks_harness.cpp
        fn tmds_tracks_files_reset();
        fn tmds_tracks_file_add(path: *const c_char, data: *const u8, len: c_int) -> c_int;
        fn tmds_tracks_set_sine(pairs: *const i16);
        fn tmds_tracks_fault() -> *const c_char;
        fn tmds_tracks_end();
        fn tmds_tracks_read_info(path: *const c_char, out4: *mut c_int) -> c_int;
        fn tmds_tracks_begin(
            mode: c_int,
            difficulty: c_int,
            track_number: c_int,
            environment: c_int,
            time_of_day: c_int,
            random: c_int,
        ) -> c_int;
        fn tmds_tracks_catalog_has(id: c_int) -> c_int;
        fn tmds_tracks_load_rows(
            name: *const c_char,
            out5: *mut c_int,
            cap: c_int,
            count: *mut c_int,
        ) -> c_int;
        fn tmds_tracks_load(name: *const c_char) -> c_int;
        fn tmds_tracks_restart() -> c_int;
        fn tmds_tracks_state(out: *mut TracksRawState) -> c_int;
        fn tmds_tracks_piece(i: c_int, pillar: c_int, out: *mut TracksRawPiece) -> c_int;
        fn tmds_tracks_piece_text(i: c_int, pillar: c_int, which: c_int) -> *const c_char;
        fn tmds_tracks_grid() -> *const u8;
        fn tmds_tracks_trigger(
            i: c_int,
            kind: *mut c_int,
            piece: *mut c_int,
            matrix12: *mut c_int,
        ) -> *const c_char;
        fn tmds_tracks_start(out: *mut TracksRawStart) -> c_int;
        fn tmds_tracks_drop(from3: *const c_int, out: *mut TracksRawHit) -> c_int;
        fn tmds_tracks_turn_start(matrix12: *const c_int) -> c_int;
        fn tmds_tracks_walk_steps(out8: *mut c_int);
        fn tmds_tracks_scene_update(camera12: *const c_int) -> c_int;
        fn tmds_tracks_scene(out: *mut TracksRawScene) -> c_int;
        fn tmds_tracks_scene_text(which: c_int) -> *const c_char;
        fn tmds_tracks_progression(
            mode: c_int,
            difficulty: c_int,
            challenge: c_int,
            environment: c_int,
            required3: *mut c_int,
            targets3: *mut c_int,
        ) -> c_int;
        fn tmds_tracks_ghost(path: *const c_char, out5: *mut c_uint) -> c_int;
        fn tmds_tracks_race_medal(
            author: c_int,
            ghosts3: *const c_uint,
            race_time: c_int,
            medal: *mut c_int,
        ) -> c_int;
        fn tmds_tracks_author_time(author: c_int, out3: *mut c_int);
        fn tmds_tracks_build_grid(
            vertices3: *const i32,
            vertex_count: c_int,
            triangles3: *const u16,
            triangle_count: c_int,
            dims3: *const u32,
            cells: *mut u16,
            min3size3: *mut i32,
            links2: *mut u16,
            link_room: c_int,
            link_count: *mut c_int,
        ) -> c_int;
        fn tmds_tracks_hud_digits(seconds: c_int, out8: *mut c_int);
        // M4: cpp/tracks_math.cpp
        fn tmds_tracks_divide(
            mode: c_int,
            numer: c_longlong,
            denom: c_longlong,
            quotient: *mut c_longlong,
            remainder: *mut c_int,
        );
        fn tmds_tracks_sqrt(param: u64) -> c_uint;

        fn tmds_cars_fault() -> *const c_char;
        fn tmds_cars_end();
        fn tmds_cars_set_sine(pairs: *const i16);
        fn tmds_cars_set_script(which: c_int, data: *const u8, len: c_int) -> c_int;
        fn tmds_cars_begin(mask: c_int, surface: c_int) -> c_int;
        fn tmds_cars_count() -> c_int;
        fn tmds_cars_number(
            car: c_int,
            i: c_int,
            name: *mut *const c_char,
            value: *mut c_int,
        ) -> c_int;
        fn tmds_cars_rest(
            car: c_int,
            vectors12: *mut c_int,
            spring: *mut c_int,
            gears: *mut CarsRawGears,
            wheels8: *mut c_int,
        ) -> c_int;
        fn tmds_cars_surface(surface: c_int, out6: *mut c_int) -> c_int;
        fn tmds_cars_gearbox(gears: *const CarsRawGears, out: *mut CarsRawGearbox) -> c_int;
        fn tmds_cars_torque(gear: c_int, rpms: *const c_int, n: c_int, out: *mut c_int) -> c_int;
        fn tmds_cars_spin(cases3: *const c_int, n: c_int, out: *mut c_int) -> c_int;
        fn tmds_cars_car(
            environment: c_int,
            skin: c_int,
            far: c_int,
            model_size3: *const c_int,
            out: *mut CarsRawPhysics,
        ) -> c_int;
        fn tmds_cars_set_skin(skin: c_int) -> c_int;
        fn tmds_cars_visual(i: c_int, out4: *mut c_int) -> *const c_char;
        fn tmds_cars_loaded(kept: c_int, i: c_int) -> *const c_char;
        fn tmds_cars_material(out4: *mut c_int) -> c_int;
        fn tmds_cars_on_surface(surface: c_int, out5: *mut c_int) -> c_int;
        fn tmds_cars_live(
            matrix12: *const c_int,
            body_roll: c_int,
            steering: c_int,
            rotation4: *const c_int,
            compression4: *const c_int,
            speed: c_int,
            state: *mut CarsRawState,
            parts: *mut CarsRawParts,
        ) -> c_int;
        fn tmds_cars_put_down(matrix12: *const c_int, state: *mut CarsRawState) -> c_int;
        fn tmds_cars_step(state: *mut CarsRawState, parts: *mut CarsRawParts) -> c_int;
        fn tmds_cars_recorded(
            matrix12: *const c_int,
            body_roll: c_int,
            steering: c_int,
            wheel_angle: c_int,
            packed: c_uint,
            recorded18: *mut c_int,
            parts: *mut CarsRawParts,
        ) -> c_int;
        fn tmds_cars_ghost_open(data: *const u8, len: c_int) -> c_int;
        fn tmds_cars_ghost_step(recorded18: *mut c_int, parts: *mut CarsRawParts) -> c_int;
        fn tmds_cars_shop(rows: *mut c_int) -> c_int;
        fn tmds_cars_shop_row(i: c_int, out5: *mut c_int, name: *mut *const c_char) -> c_int;
        fn tmds_cars_shop_locks(bits289: *const u8) -> c_int;
        fn tmds_cars_skin_locked(
            car: c_int,
            skin: c_int,
            cheats: c_uint,
            locked: *mut c_int,
        ) -> c_int;

        fn tmds_ghosts_fault() -> *const c_char;
        fn tmds_ghosts_end();
        fn tmds_ghosts_load(data: *const u8, len: c_int, loaded: *mut c_int) -> c_int;
        fn tmds_ghosts_header(
            out4: *mut c_uint,
            times: *mut *const c_uint,
            time_count: *mut c_int,
            data: *mut *const u8,
            held: *mut c_int,
        ) -> c_int;
        fn tmds_ghosts_time(checkpoint: c_uint, lap: c_uint, out: *mut c_uint) -> c_int;
        fn tmds_ghosts_track(
            environment: c_int,
            laps: c_int,
            checkpoints: c_int,
            pieces2: *const c_int,
            piece_count: c_int,
            start: c_int,
            triggers14: *const c_int,
            trigger_count: c_int,
        ) -> c_int;
        fn tmds_ghosts_restart(start12: *const c_int) -> c_int;
        fn tmds_ghosts_step(out: *mut GhostsRawStep) -> c_int;
        fn tmds_ghosts_live_begin(start12: *const c_int, size: c_uint) -> c_int;
        fn tmds_ghosts_live_start() -> c_int;
        fn tmds_ghosts_live_step(
            after12: *const c_int,
            return12: *const c_int,
            error: c_int,
            out: *mut GhostsRawStep,
        ) -> c_int;
        fn tmds_ghosts_event(i: c_int, out: *mut GhostsRawSplit) -> c_int;
        fn tmds_ghosts_split(
            number: c_int,
            laps: c_int,
            laps_left: c_int,
            clock: c_int,
            out: *mut GhostsRawSplit,
        ) -> c_int;
        fn tmds_ghosts_write_begin(
            detail: c_int,
            laps: c_uint,
            checkpoints: c_uint,
            size: c_uint,
        ) -> c_int;
        fn tmds_ghosts_write(
            matrix12: *const c_int,
            steering: c_int,
            body_roll: c_int,
            compression4: *const c_int,
            state16: *mut c_int,
        ) -> c_int;
        fn tmds_ghosts_written(
            data: *mut *const u8,
            len: *mut c_int,
            times: *mut *const c_uint,
            time_count: *mut c_int,
        ) -> c_int;
        fn tmds_ghosts_set_time(checkpoint: c_uint, lap: c_uint, time: c_uint) -> c_int;

        fn tmds_ui_fault() -> *const c_char;
        fn tmds_ui_text_end();
        fn tmds_ui_text_load(chunk: *const u8, len: c_int) -> c_int;
        fn tmds_ui_text_font_new(
            line_height: c_int,
            space: c_int,
            upper: c_int,
            widths256: *const u8,
            cells256: *const u8,
        ) -> c_int;
        fn tmds_ui_text_font(
            font: c_int,
            widths256: *mut u8,
            cells256: *mut u8,
            line_height: *mut c_int,
            resource: *mut *const c_char,
        ) -> c_int;
        fn tmds_ui_text_layout(
            font: c_int,
            text: *const c_char,
            x: c_int,
            y: c_int,
            halign: c_int,
            valign: c_int,
            width: c_int,
            size2: *mut c_int,
            glyphs3: *mut *const [c_int; 3],
            count: *mut c_int,
        ) -> c_int;
        fn tmds_ui_text_width(font: c_int, text: *const c_char, width: *mut c_int) -> c_int;
        fn tmds_ui_text_piece_bar(
            environment: c_int,
            pieces: *const c_int,
            count: c_int,
            scroll: c_int,
            cells5: *mut c_int,
            pictures: *mut *const c_char,
            colours: *mut *const c_char,
        ) -> c_int;
        fn tmds_ui_pictures_end();
        fn tmds_ui_pictures_file(path: *const c_char, data: *const u8, len: c_int) -> c_int;
        fn tmds_ui_pictures_screen(
            language: *const c_char,
            name: *const c_char,
            x: c_int,
            y: c_int,
            out: *mut UiRawScreen,
        ) -> c_int;
        fn tmds_ui_pictures_sprites(
            cells: *const u8,
            cells_len: c_int,
            chars: *const u8,
            chars_len: c_int,
            count: *mut c_int,
        ) -> c_int;
        fn tmds_ui_pictures_objects(
            cell: c_int,
            x: c_int,
            y: c_int,
            depth: c_int,
            palette_offset: c_int,
            shift: c_int,
            slot: c_int,
            out: *mut UiRawObjects,
        ) -> c_int;
        fn tmds_ui_pictures_draw(
            cell: c_int,
            object: c_int,
            x: c_int,
            y: c_int,
            row: c_int,
            clear: c_int,
        ) -> c_int;
        fn tmds_ui_pictures_bitmap(pixels: *mut u8);
        fn tmds_ui_sound_end();
        fn tmds_ui_sound_open(data: *const u8, len: c_int) -> c_int;
        fn tmds_ui_sound_name(
            list: c_int,
            i: c_int,
            name: *mut *const c_char,
            number: *mut c_int,
            sequence: *mut c_int,
        ) -> c_int;
        fn tmds_ui_sound_load(name: *const c_char) -> c_int;
        fn tmds_ui_sound_situation(kind: c_int, environment: c_int, skin: c_int) -> c_int;
        fn tmds_ui_sound_started(kind: *mut c_int, out: *mut UiRawSound) -> c_int;
        fn tmds_ui_sound_play(name: *const c_char, music: c_int) -> c_int;
        fn tmds_ui_sound_banks(banks: *mut *const c_int, count: *mut c_int) -> c_int;
        fn tmds_ui_sound_instrument(
            bank: c_int,
            program: c_int,
            key: c_int,
            out: *mut UiRawInstrument,
        ) -> c_int;
        fn tmds_ui_sound_clock() -> c_int;
        fn tmds_ui_sound_timer(timer: c_int, pitch: c_int) -> c_int;
        fn tmds_ui_sound_volume(values: *const u8, count: c_int, decibel: *mut c_int) -> c_int;
        // M8: cpp/tracks_harness.cpp
        fn tmds_tracks_packed(bytes: *const u8, len: c_int) -> c_int;
        fn tmds_tracks_unpack_info(bytes: *const u8, out: *mut GameTrackInfo) -> c_int;
        fn tmds_tracks_unpack(
            out: *mut GameTrackInfo,
            out5: *mut c_int,
            cap: c_int,
            count: *mut c_int,
        ) -> c_int;
        fn tmds_tracks_pack(
            name: *const c_char,
            rows5: *const c_int,
            rows: c_int,
            grid: c_int,
            info: *mut GameTrackInfo,
            out: *mut u8,
            len: *mut c_int,
        ) -> c_int;
        fn tmds_tracks_load_packed(editor: c_int) -> c_int;
        fn tmds_tracks_check(result: *mut c_int, valid: *mut c_int, laps: *mut c_int) -> c_int;
        fn tmds_tracks_edit_begin() -> c_int;
        fn tmds_tracks_solve_begin() -> c_int;
        fn tmds_tracks_edit_stock(out20: *mut c_int) -> c_int;
        fn tmds_tracks_edit_drive() -> c_int;
        fn tmds_tracks_edit(
            op: c_int,
            block5: *const c_int,
            slot: c_int,
            done: *mut c_int,
        ) -> c_int;
        fn tmds_tracks_edit_state(
            rows635: *mut c_int,
            grid8000: *mut u8,
            full: *mut c_int,
        ) -> c_int;
        fn tmds_tracks_top_row(id: c_int, row: *mut c_int) -> c_int;
        fn tmds_tracks_custom_medal(platform: c_int, value: c_int, medal: *mut c_int) -> c_int;
        // M8: cpp/saves_harness.cpp
        fn tmds_saves_chip(bytes: *const u8);
        fn tmds_saves_chip_read(bytes: *mut u8, touched: *mut u8);
        fn tmds_saves_power(left: c_int) -> c_int;
        fn tmds_saves_probe(out: *mut SavesRawProbe) -> c_int;
        fn tmds_saves_load(result: *mut c_int, reset: *mut c_int) -> c_int;
        fn tmds_saves_state(sizes60: *mut c_int, tables20: *mut c_int, count: *mut c_int) -> c_int;
        fn tmds_saves_fill(bytes: *const u8) -> c_int;
        fn tmds_saves_names(profile: c_int, name: *const c_char, player: *const c_char) -> c_int;
        fn tmds_saves_store(n: c_int, data: *const u8, len: c_int, slot: *mut c_int) -> c_int;
        fn tmds_saves_delete(n: c_int) -> c_int;
        fn tmds_saves_save(track: c_int, result: *mut c_int) -> c_int;
        fn tmds_saves_track(
            n: c_int,
            data540: *mut u8,
            len: *mut c_int,
            slot: *mut c_int,
            error: *mut c_int,
            info: *mut GameTrackInfo,
        ) -> c_int;
        fn tmds_saves_register(
            image: *const u8,
            at: c_int,
            bits: c_int,
            value: *mut c_uint,
        ) -> c_int;
        fn tmds_saves_parse_info(data: *const u8, info: *mut GameTrackInfo) -> c_int;
        fn tmds_saves_author_run(
            platform: c_int,
            time: c_int,
            retries: c_int,
            info: *mut GameTrackInfo,
            validated: *mut c_int,
        ) -> c_int;
    }

    // ---- M8 ----
    // Common precondition: the caller holds the game lock (`crate::lock::game`). The functions on tracks behave as M4's, those on
    // saves as M7's (`ui_result`, whose fault text they share): they check their order and their numbers themselves and catch every
    // C++ exception.

    /// The packed track the next calls read; copied. Precondition: it passed `tracks::gate::packed` for the run, or only its header
    /// is read.
    pub fn tracks_packed(bytes: &[u8]) -> Result<(), String> {
        let len = c_int::try_from(bytes.len()).map_err(|_| "2 GiB or more".to_owned())?;
        // SAFETY: valid for its length, which the glue compares with its buffer; common precondition.
        tracks_result(unsafe { tmds_tracks_packed(bytes.as_ptr(), len) })
    }

    pub fn tracks_unpack_info(bytes: &[u8; HEADER_BYTES]) -> Result<GameTrackInfo, String> {
        let mut out = GameTrackInfo::default();
        // SAFETY: trackLoaderUnpackInfo reads 409 bits, which are 52 bytes; a live struct of the glue's layout; common precondition.
        tracks_result(unsafe { tmds_tracks_unpack_info(bytes.as_ptr(), &mut out) })?;
        Ok(out)
    }

    /// `trackLoaderUnpack` of the last [`tracks_packed`], which passed the gate for the run.
    pub fn tracks_unpack() -> Result<(GameTrackInfo, Vec<[i32; 5]>), String> {
        const CAP: usize = 127;
        let mut info = GameTrackInfo::default();
        let mut out = vec![[0; 5]; CAP];
        let mut count = 0;
        // SAFETY: precondition; `out` has room for CAP x 5 ints and the glue writes at most CAP rows; common precondition.
        tracks_result(unsafe {
            tmds_tracks_unpack(&mut info, out.as_mut_ptr().cast(), CAP as c_int, &mut count)
        })?;
        let n = usize::try_from(count).unwrap_or(usize::MAX);
        if n > CAP {
            return Err(format!("{n} pieces, more than {CAP}"));
        }
        out.truncate(n);
        Ok((info, out))
    }

    /// `trackLoaderPack`: the bytes, and the header as packed. Preconditions: a script's name as for [`tracks_load_rows`]; the ids of
    /// `rows` (id, rotation 0..=3, cell 0..=19) are in the loaded catalog; with `grid` at most 126 pieces, else 127.
    pub fn tracks_pack(
        name: Option<&CStr>,
        rows: &[[i32; 5]],
        grid: bool,
        mut info: GameTrackInfo,
    ) -> Result<(Vec<u8>, GameTrackInfo), String> {
        let count = c_int::try_from(rows.len()).map_err(|_| "too many pieces".to_owned())?;
        let mut out = vec![0; 0x250];
        let mut len = 0;
        // SAFETY: preconditions; `rows` is valid for `count` x 5 ints; `out` has the 0x250 bytes the game's caller gives, and 127
        // pieces take 496; common precondition.
        tracks_result(unsafe {
            tmds_tracks_pack(
                name.map_or(std::ptr::null(), CStr::as_ptr),
                rows.as_ptr().cast(),
                count,
                grid.into(),
                &mut info,
                out.as_mut_ptr(),
                &mut len,
            )
        })?;
        out.truncate(usize::try_from(len).unwrap_or(0));
        Ok((out, info))
    }

    /// `raceTrackLoad`, or the editor's load, of the last [`tracks_packed`]. Preconditions: it passed the gate for the run, with
    /// cells 0..=19; at most 126 pieces for the editor.
    pub fn tracks_load_packed(editor: bool) -> Result<(), String> {
        // SAFETY: preconditions; common precondition.
        tracks_result(unsafe { tmds_tracks_load_packed(editor.into()) })
    }

    /// The check screen's result, whether the track is valid, and its laps afterwards.
    pub fn tracks_check() -> Result<(i32, bool, i32), String> {
        let (mut result, mut valid, mut laps) = (0, 0, 0);
        // SAFETY: writable ints; common precondition.
        tracks_result(unsafe { tmds_tracks_check(&mut result, &mut valid, &mut laps) })?;
        Ok((result, valid != 0, laps))
    }

    /// The editor with the last [`tracks_packed`]. Preconditions: as [`tracks_load_packed`] for the editor.
    pub fn tracks_edit_begin() -> Result<(), String> {
        // SAFETY: preconditions; common precondition.
        tracks_result(unsafe { tmds_tracks_edit_begin() })
    }

    /// The race setup's puzzle in the editor. Preconditions: its table and its layout passed the gate; at most 126 pieces, all of them in
    /// the loaded catalog.
    pub fn tracks_solve_begin() -> Result<(), String> {
        // SAFETY: preconditions; common precondition.
        tracks_result(unsafe { tmds_tracks_solve_begin() })
    }

    /// The bar's ten slots: a block's id and how many are left.
    pub fn tracks_edit_stock() -> Result<[[i32; 2]; 10], String> {
        let mut out = [[0; 2]; 10];
        // SAFETY: room for 20 ints, which is what the glue writes; common precondition.
        tracks_result(unsafe { tmds_tracks_edit_stock(out.as_mut_ptr().cast()) })?;
        Ok(out)
    }

    /// The editor's blocks as the race's track, for [`tracks_restart`].
    pub fn tracks_edit_drive() -> Result<(), String> {
        // SAFETY: the glue looks whether there is an editor; common precondition.
        tracks_result(unsafe { tmds_tracks_edit_drive() })
    }

    /// One step in the editor (the glue lists the numbers of `op`), and whether the game did it. Preconditions: `block` (id, rotation
    /// 0..=3, cell 0..=19) is in the loaded catalog; a moved block keeps its id.
    pub fn tracks_edit(op: i32, block: [i32; 5], slot: i32) -> Result<bool, String> {
        let mut done = 0;
        // SAFETY: five readable ints, one writable; the glue checks the slot; preconditions; common precondition.
        tracks_result(unsafe { tmds_tracks_edit(op, block.as_ptr(), slot, &mut done) })?;
        Ok(done != 0)
    }

    /// The editor's 127 slots (id, rotation, cell; id 0: empty), its grid (y, x, z), and whether it is full.
    #[allow(clippy::type_complexity)]
    pub fn tracks_edit_state() -> Result<(Vec<[i32; 5]>, Vec<u8>, bool), String> {
        let mut rows = vec![[0; 5]; 127];
        let mut grid = vec![0; 8000];
        let mut full = 0;
        // SAFETY: room for 127 x 5 ints and for 8000 bytes, which is what the glue writes; common precondition.
        tracks_result(unsafe {
            tmds_tracks_edit_state(rows.as_mut_ptr().cast(), grid.as_mut_ptr(), &mut full)
        })?;
        Ok((rows, grid, full != 0))
    }

    /// The highest row of a block. Precondition: the id is in the loaded catalog.
    pub fn tracks_top_row(id: i32) -> Result<i32, String> {
        let mut row = 0;
        // SAFETY: a writable int; precondition; common precondition.
        tracks_result(unsafe { tmds_tracks_top_row(id, &mut row) })?;
        Ok(row)
    }

    /// The medal on the last [`tracks_packed`], of which only the header is read.
    pub fn tracks_custom_medal(platform: bool, value: i32) -> Result<i32, String> {
        let mut medal = 0;
        // SAFETY: a writable int; common precondition.
        tracks_result(unsafe { tmds_tracks_custom_medal(platform.into(), value, &mut medal) })?;
        Ok(medal)
    }

    /// `TableCheck` in `cpp/saves_harness.cpp`.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct SavesRawTable {
        pub offset: i32,
        pub size: i32,
        pub good: i32,
        pub markers: i32,
        pub good_markers: i32,
    }

    /// `TmdsSaveSlot`.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct SavesRawSlot {
        pub size: i32,
        pub error: [i32; 2],
        pub same: i32,
        pub wrong_markers: [i32; 2],
    }

    /// `TmdsSaveProbe`.
    #[repr(C)]
    pub struct SavesRawProbe {
        pub tables: [SavesRawTable; 10],
        pub slots: [SavesRawSlot; 60],
    }

    /// `tmds_saves_track`'s outputs.
    pub struct SavesRawTrack {
        pub data: Vec<u8>,
        pub slot: i32,
        pub error: i32,
        pub info: GameTrackInfo,
    }

    /// Another chip, the game off, the power on.
    pub fn saves_chip(bytes: &[u8; CHIP_SIZE]) {
        // SAFETY: 64 KiB, copied; the glue nulls what it frees; common precondition.
        unsafe { tmds_saves_chip(bytes.as_ptr()) }
    }

    pub fn saves_chip_read() -> (Vec<u8>, Vec<u8>) {
        let (mut bytes, mut touched) = (vec![0; CHIP_SIZE], vec![0; CHIP_SIZE]);
        // SAFETY: 64 KiB writable each; common precondition.
        unsafe { tmds_saves_chip_read(bytes.as_mut_ptr(), touched.as_mut_ptr()) };
        (bytes, touched)
    }

    pub fn saves_power(left: i32) -> i32 {
        // SAFETY: plain numbers; common precondition.
        unsafe { tmds_saves_power(left) }
    }

    pub fn saves_probe() -> Result<SavesRawProbe, UiFailure> {
        let mut out = SavesRawProbe {
            tables: Default::default(),
            slots: [SavesRawSlot::default(); 60],
        };
        // SAFETY: a live struct of the glue's layout; common precondition.
        ui_result(unsafe { tmds_saves_probe(&mut out) })?;
        Ok(out)
    }

    pub fn saves_load() -> Result<(i32, bool), UiFailure> {
        let (mut result, mut reset) = (0, 0);
        // SAFETY: writable ints; common precondition.
        ui_result(unsafe { tmds_saves_load(&mut result, &mut reset) })?;
        Ok((result, reset != 0))
    }

    /// The 60 sizes, the ten tables' offsets and sizes, the number of tracks.
    #[allow(clippy::type_complexity)]
    pub fn saves_state() -> Result<([i32; 60], [[i32; 2]; 10], i32), UiFailure> {
        let (mut sizes, mut tables, mut count) = ([0; 60], [[0; 2]; 10], 0);
        // SAFETY: 60, 20 and one writable ints; common precondition.
        ui_result(unsafe {
            tmds_saves_state(sizes.as_mut_ptr(), tables.as_mut_ptr().cast(), &mut count)
        })?;
        Ok((sizes, tables, count))
    }

    pub fn saves_fill(bytes: &[u8; CHIP_SIZE]) -> Result<(), UiFailure> {
        // SAFETY: 64 KiB, copied; common precondition.
        ui_result(unsafe { tmds_saves_fill(bytes.as_ptr()) })
    }

    pub fn saves_names(profile: i32, name: &CStr, player: &CStr) -> Result<(), UiFailure> {
        // SAFETY: NUL-terminated; the game cuts names at ten characters; common precondition.
        ui_result(unsafe { tmds_saves_names(profile, name.as_ptr(), player.as_ptr()) })
    }

    pub fn saves_store(n: i32, data: &[u8]) -> Result<i32, UiFailure> {
        let mut slot = 0;
        // SAFETY: valid for its length, which the glue compares with the game's buffer; common precondition.
        ui_result(unsafe { tmds_saves_store(n, data.as_ptr(), ui_int(data.len())?, &mut slot) })?;
        Ok(slot)
    }

    pub fn saves_delete(n: i32) -> Result<(), UiFailure> {
        // SAFETY: the glue checks the number; common precondition.
        ui_result(unsafe { tmds_saves_delete(n) })
    }

    pub fn saves_save(track: bool) -> Result<i32, UiFailure> {
        let mut result = 0;
        // SAFETY: a writable int; common precondition.
        ui_result(unsafe { tmds_saves_save(track.into(), &mut result) })?;
        Ok(result)
    }

    pub fn saves_track(n: i32) -> Result<SavesRawTrack, UiFailure> {
        let mut data = vec![0; TRACK_BUFFER];
        let (mut len, mut slot, mut error) = (0, 0, 0);
        let mut info = GameTrackInfo::default();
        // SAFETY: the glue writes the game's whole buffer, TRACK_BUFFER bytes; live out-parameters; common precondition.
        ui_result(unsafe {
            tmds_saves_track(
                n,
                data.as_mut_ptr(),
                &mut len,
                &mut slot,
                &mut error,
                &mut info,
            )
        })?;
        data.truncate(usize::try_from(len).unwrap_or(0));
        Ok(SavesRawTrack {
            data,
            slot,
            error,
            info,
        })
    }

    pub fn saves_register(image: &[u8; CHIP_SIZE], at: i32, bits: i32) -> Result<u32, UiFailure> {
        let mut value = 0;
        // SAFETY: 64 KiB, copied; the glue checks the place; common precondition.
        ui_result(unsafe { tmds_saves_register(image.as_ptr(), at, bits, &mut value) })?;
        Ok(value)
    }

    pub fn saves_parse_info(bytes: &[u8; HEADER_BYTES]) -> Result<GameTrackInfo, UiFailure> {
        let mut out = GameTrackInfo::default();
        // SAFETY: parseInfo reads 409 bits, which are 52 bytes; a live struct of the glue's layout; common precondition.
        ui_result(unsafe { tmds_saves_parse_info(bytes.as_ptr(), &mut out) })?;
        Ok(out)
    }

    pub fn saves_author_run(
        platform: bool,
        time: i32,
        retries: u8,
    ) -> Result<(GameTrackInfo, bool), UiFailure> {
        let (mut out, mut validated) = (GameTrackInfo::default(), 0);
        // SAFETY: live out-parameters; the sums wrap (MSVC, and -fwrapv elsewhere); common precondition.
        ui_result(unsafe {
            tmds_saves_author_run(
                platform.into(),
                time,
                retries.into(),
                &mut out,
                &mut validated,
            )
        })?;
        Ok((out, validated != 0))
    }

    // ---- M4 ----
    // Common precondition: the caller holds the game lock (`crate::lock::game`): the run, the file table and the records are
    // process-global in the glue. Entry points that return a status (read with `tracks_result`) check their own order (a call
    // out of order returns 2 and does nothing), catch every C++ exception, and report a fault as an error. The others are
    // `noexcept` in the glue and end the process instead, so nothing unwinds into Rust. What the glue cannot check is stated
    // on each function.

    /// `TmdsTrackStateOut` in `cpp/tracks_harness.cpp`.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct TracksRawState {
        pub piece_count: i32,
        pub info_lap_count: i32,
        pub info_environment: i32,
        pub info_time_of_day: i32,
        pub info_author_time: i32,
        pub info_medals: [i32; 3],
        pub info_has_author_name: i32,
        pub lap_count: i32,
        pub multilap: i32,
        pub start_piece: i32,
        pub starts: i32,
        pub finishes: i32,
        pub checkpoint_count: i32,
        pub start_model_is_start_piece: i32,
        pub phantom_reads: i32,
        pub phantom_alias: i32,
        pub cells_outside: i32,
        pub triggers: i32,
        pub laps_left: i32,
    }

    /// `TmdsTrackPieceOut`.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct TracksRawPiece {
        pub id: i32,
        pub shape_id: i32,
        pub dup_index: i32,
        pub checkpoint_number: i32,
        pub position: [i32; 3],
        pub grid_pos: [i32; 3],
        pub rotation: i32,
        pub raised: i32,
        pub has_low_model: i32,
        pub fixed: i32,
        pub pillar_count: i32,
        pub matrix: [i32; 12],
        pub has_low: i32,
        pub low_matrix: [i32; 12],
    }

    /// `TmdsTrackHitOut`.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct TracksRawHit {
        pub hits: i32,
        pub what: i32,
        pub distance: i32,
        pub point: [i32; 3],
        pub normal: [i32; 3],
        pub surface: i32,
        pub triangle: i32,
    }

    /// `TmdsTrackStartOut`.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct TracksRawStart {
        pub respawn_position: [i32; 3],
        pub respawn_direction: [i32; 3],
        pub respawn_checkpoint: i32,
        pub start_matrix: [i32; 12],
        pub shapes: i32,
    }

    /// `TmdsTrackSceneOut`.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct TracksRawScene {
        pub fog_color: [i32; 4],
        pub material0: [[i32; 4]; 3],
        pub ground_color: [i32; 4],
        pub material1: [[i32; 4]; 3],
        pub sky_spin_speed: i32,
        pub sky_angle: i32,
        pub balloon_variant: i32,
        pub random_calls: i32,
        pub sky_draw_order: i32,
        pub sky_scale: [i32; 3],
        pub sky_matrix: [i32; 12],
        pub ground_draw_order: i32,
        pub lights: [[i32; 3]; 4],
        pub light_colors: [[i32; 4]; 4],
        pub light_sets: [i32; 4],
        pub light_mask: [i32; 2],
        pub slot_colors: [[[i32; 4]; 3]; 2],
        pub fog_on: i32,
        pub fog_slope: i32,
        pub fog_offset: i32,
        pub fog_call_color: [i32; 4],
        pub backdrop_draw_order: [i32; 4],
        pub backdrop_matrix: [[i32; 12]; 4],
        pub far_clip: i32,
        pub near_clip: i32,
        pub ground_normal: [i32; 3],
        pub ground_surface: i32,
        pub loaded_models: i32,
        pub kept_models: i32,
    }

    /// The glue's result code as a `Result`, with the fault it recorded.
    fn tracks_result(code: c_int) -> Result<(), String> {
        match code {
            0 => Ok(()),
            1 => {
                // SAFETY: the glue returns a NUL-terminated string of its own, copied at once; common precondition.
                let why = unsafe { c_bytes(tmds_tracks_fault()) }.unwrap_or_default();
                Err(String::from_utf8_lossy(&why).into_owned())
            }
            _ => Err("a glue function was called out of order".into()),
        }
    }

    /// Ends the run and forgets every file.
    pub fn tracks_files_reset() {
        // SAFETY: frees what the glue made, exactly once (it nulls its pointers); common precondition.
        unsafe { tmds_tracks_files_reset() }
    }

    /// Registers a file, or (`None`) only that it exists.
    ///
    /// Precondition: `data` stays alive and unmoved until the next [`tracks_files_reset`] (`tracks::TrackGame` borrows the
    /// owner and resets on drop), and passed `tracks::gate` for what the game code reads it as.
    pub fn tracks_file_add(path: &CStr, data: Option<&[u8]>) -> Result<(), String> {
        let (p, len) = match data {
            None => (std::ptr::null(), 0),
            Some(d) => (
                d.as_ptr(),
                c_int::try_from(d.len()).map_err(|_| "2 GiB or more".to_owned())?,
            ),
        };
        // SAFETY: `path` is NUL-terminated and copied; the glue keeps `p`, valid for `len` bytes as the precondition says.
        tracks_result(unsafe { tmds_tracks_file_add(path.as_ptr(), p, len) })
    }

    pub fn tracks_set_sine(pairs: &[i16; 4096 * 2]) {
        // SAFETY: the glue copies 8192 s16; common precondition.
        unsafe { tmds_tracks_set_sine(pairs.as_ptr()) }
    }

    pub fn tracks_end() {
        // SAFETY: as tracks_files_reset.
        unsafe { tmds_tracks_end() }
    }

    /// `raceSetupReadTrackInfo`: environment, time of day, laps (-1: no row), author time. Precondition: the script the name
    /// resolves to passed the gate as a `Track` table.
    pub fn tracks_read_info(name: &CStr) -> Result<[i32; 4], String> {
        let mut out = [0; 4];
        // SAFETY: precondition; four writable ints; common precondition.
        tracks_result(unsafe { tmds_tracks_read_info(name.as_ptr(), out.as_mut_ptr()) })?;
        Ok(out)
    }

    /// `TrackScene::TrackScene` and `trackSceneLoad`. Preconditions: environment and time of day 0..=2, difficulty 0..=5
    /// (they index the game's tables), and the scripts it opens (`config/tracks`, the environment's `TrackPieceLayout` and
    /// `PieceData`), if registered with contents, passed the gate: the game reads their globals without a check. One that is
    /// missing or withheld ends the run with an error (an exception in the glue); `tracks::TrackGame` refuses it before.
    pub fn tracks_begin(
        mode: i32,
        difficulty: i32,
        track_number: i32,
        environment: i32,
        time_of_day: i32,
        random: i32,
    ) -> Result<(), String> {
        // SAFETY: preconditions; common precondition.
        tracks_result(unsafe {
            tmds_tracks_begin(
                mode,
                difficulty,
                track_number,
                environment,
                time_of_day,
                random,
            )
        })
    }

    pub fn tracks_catalog_has(id: i32) -> bool {
        // SAFETY: a map lookup in the glue (false without a catalog); common precondition.
        unsafe { tmds_tracks_catalog_has(id) != 0 }
    }

    /// `trackLoaderLoadTrack` alone: (id, rotation, x, y, z) per piece. Preconditions: the table passed the gate and every id
    /// in it is in the loaded catalog.
    pub fn tracks_load_rows(name: &CStr) -> Result<Vec<[i32; 5]>, String> {
        const CAP: usize = 127;
        let mut out = vec![[0; 5]; CAP];
        let mut count = 0;
        // SAFETY: preconditions; `out` has room for CAP x 5 ints and the glue writes at most CAP rows.
        tracks_result(unsafe {
            tmds_tracks_load_rows(
                name.as_ptr(),
                out.as_mut_ptr().cast(),
                CAP as c_int,
                &mut count,
            )
        })?;
        let n = usize::try_from(count).unwrap_or(usize::MAX);
        if n > CAP {
            return Err(format!("{n} pieces, more than {CAP}"));
        }
        out.truncate(n);
        Ok(out)
    }

    /// `raceTrackLoad` (`None`), or the editor's load of a script. Preconditions as [`tracks_load_rows`], for the table the
    /// race setup names or `name`; at most 127 pieces, 126 for the editor's grid.
    pub fn tracks_load(name: Option<&CStr>) -> Result<(), String> {
        // SAFETY: preconditions; NULL selects raceTrackLoad; common precondition.
        tracks_result(unsafe { tmds_tracks_load(name.map_or(std::ptr::null(), CStr::as_ptr)) })
    }

    /// `RaceState::restart(TRUE)`. Precondition: the track has a start piece.
    pub fn tracks_restart() -> Result<(), String> {
        // SAFETY: precondition; common precondition.
        tracks_result(unsafe { tmds_tracks_restart() })
    }

    pub fn tracks_state() -> Result<TracksRawState, String> {
        let mut out = TracksRawState::default();
        // SAFETY: `out` is a live struct of the glue's layout; common precondition.
        tracks_result(unsafe { tmds_tracks_state(&mut out) })?;
        Ok(out)
    }

    /// Piece `i`, or its pillar part (`pillar` 0..=3; -1: the piece). `None` when there is none (the glue checks both).
    pub fn tracks_piece(i: i32, pillar: i32) -> Option<TracksRawPiece> {
        let mut out = TracksRawPiece::default();
        // SAFETY: `out` is a live struct of the glue's layout; common precondition.
        (unsafe { tmds_tracks_piece(i, pillar, &mut out) } == 0).then_some(out)
    }

    pub fn tracks_piece_text(i: i32, pillar: i32, which: i32) -> Option<Vec<u8>> {
        // SAFETY: NULL or a NUL-terminated string the piece owns, copied at once; common precondition.
        unsafe { c_bytes(tmds_tracks_piece_text(i, pillar, which)) }
    }

    pub fn tracks_grid() -> Option<Vec<u8>> {
        // SAFETY: NULL or the 8000 bytes of `RaceTrack::grid`, copied at once; common precondition.
        unsafe {
            let p = tmds_tracks_grid();
            (!p.is_null()).then(|| std::slice::from_raw_parts(p, 8000).to_vec())
        }
    }

    /// A trigger: name, kind (0 finish, 1 checkpoint), piece index (-1 none), matrix.
    pub type TracksRawTrigger = (Vec<u8>, i32, i32, [i32; 12]);

    pub fn tracks_triggers() -> Vec<TracksRawTrigger> {
        let mut out = Vec::new();
        for i in 0..c_int::MAX {
            let (mut kind, mut piece, mut m) = (0, 0, [0; 12]);
            // SAFETY: live out-parameters; the glue returns NULL past the last trigger, else a string it owns, copied at
            // once; common precondition.
            let name = unsafe {
                c_bytes(tmds_tracks_trigger(
                    i,
                    &mut kind,
                    &mut piece,
                    m.as_mut_ptr(),
                ))
            };
            match name {
                Some(name) => out.push((name, kind, piece, m)),
                None => break,
            }
        }
        out
    }

    pub fn tracks_start() -> Result<TracksRawStart, String> {
        let mut out = TracksRawStart::default();
        // SAFETY: `out` is a live struct of the glue's layout; common precondition.
        tracks_result(unsafe { tmds_tracks_start(&mut out) })?;
        Ok(out)
    }

    pub fn tracks_drop(from: [i32; 3]) -> Result<TracksRawHit, String> {
        let mut out = TracksRawHit::default();
        // SAFETY: three readable ints, `out` a live struct of the glue's layout; the meshes in the collision world passed the
        // gate; common precondition.
        tracks_result(unsafe { tmds_tracks_drop(from.as_ptr(), &mut out) })?;
        Ok(out)
    }

    /// Turns the start piece's collision mesh. Precondition: rotation entries within +-0x1000, translation within +-2^24.
    pub fn tracks_turn_start(matrix: [i32; 12]) -> Result<(), String> {
        // SAFETY: twelve readable ints; the products of values in the precondition's range fit the game's 64-bit sums; common
        // precondition.
        tracks_result(unsafe { tmds_tracks_turn_start(matrix.as_ptr()) })
    }

    pub fn tracks_walk_steps() -> [i32; 8] {
        let mut out = [0; 8];
        // SAFETY: eight writable ints; common precondition.
        unsafe { tmds_tracks_walk_steps(out.as_mut_ptr()) };
        out
    }

    /// `CollisionMesh::createGrid`: cells, origin and size, links. Precondition (checked by `tracks::game_build_grid`): the corners of the
    /// triangles exist, no triangle lies in a cell outside, no dimension is 0, and there are fewer than 65 535 links.
    #[expect(clippy::type_complexity, reason = "three lists of the glue")]
    pub fn tracks_build_grid(
        vertices: &[[i32; 3]],
        triangles: &[[u16; 3]],
        dims: [u32; 3],
    ) -> Result<(Vec<u16>, [[i32; 3]; 2], Vec<[u16; 2]>), String> {
        let mut cells = vec![0; dims.iter().map(|d| *d as usize).product()];
        let mut room = [[0; 3]; 2];
        let mut links = vec![[0; 2]; 0xFFFF];
        let mut count = 0;
        // SAFETY: the lists are as long as the counts say, `cells` holds the product of `dims`, `links` as many as `link_room`; the rest
        // is the precondition; common precondition.
        tracks_result(unsafe {
            tmds_tracks_build_grid(
                vertices.as_ptr().cast(),
                vertices.len() as c_int,
                triangles.as_ptr().cast(),
                triangles.len() as c_int,
                dims.as_ptr(),
                cells.as_mut_ptr(),
                room.as_mut_ptr().cast(),
                links.as_mut_ptr().cast(),
                links.len() as c_int,
                &mut count,
            )
        })?;
        links.truncate(count as usize);
        Ok((cells, room, links))
    }

    /// The glue's divider unit: `mode` 0 32/32, 1 64/32, 2 64/64. (quotient, the remainder's low word).
    pub fn tracks_divide(mode: i32, numer: i64, denom: i64) -> (i64, i32) {
        let (mut q, mut r) = (0, 0);
        // SAFETY: defined for every operand; two live out-parameters; the operand registers are statics (common precondition).
        unsafe { tmds_tracks_divide(mode, numer, denom, &mut q, &mut r) };
        (q, r)
    }

    pub fn tracks_sqrt(param: u64) -> u32 {
        // SAFETY: defined for every operand; the register is a static (common precondition).
        unsafe { tmds_tracks_sqrt(param) }
    }

    pub fn tracks_scene_update(camera: [i32; 12]) -> Result<(), String> {
        // SAFETY: twelve readable ints; common precondition.
        tracks_result(unsafe { tmds_tracks_scene_update(camera.as_ptr()) })
    }

    pub fn tracks_scene() -> Result<TracksRawScene, String> {
        let mut out = TracksRawScene::default();
        // SAFETY: `out` is a live struct of the glue's layout; common precondition.
        tracks_result(unsafe { tmds_tracks_scene(&mut out) })?;
        Ok(out)
    }

    pub fn tracks_scene_text(which: i32) -> Option<Vec<u8>> {
        // SAFETY: NULL or a NUL-terminated string of the glue's, copied at once; common precondition.
        unsafe { c_bytes(tmds_tracks_scene_text(which)) }
    }

    /// The medals required and the targets of a challenge. Preconditions: mode 7 or 8, difficulty 0..=4, challenge 0..=2,
    /// and the three progression scripts are registered with contents that passed the gate (every index filled).
    pub fn tracks_progression(
        mode: i32,
        difficulty: i32,
        challenge: i32,
    ) -> Result<([i32; 3], [i32; 3]), String> {
        let (mut required, mut targets) = ([0; 3], [0; 3]);
        // SAFETY: preconditions; three writable ints each; common precondition.
        tracks_result(unsafe {
            tmds_tracks_progression(
                mode,
                difficulty,
                challenge,
                0,
                required.as_mut_ptr(),
                targets.as_mut_ptr(),
            )
        })?;
        Ok((required, targets))
    }

    /// `CarRecording::loadFile`: [read, finish time, laps, checkpoints, data size]. Precondition: the file passed the gate or
    /// is missing (the game tests `isOpen`).
    pub fn tracks_ghost(path: &CStr) -> Result<[u32; 5], String> {
        let mut out = [0; 5];
        // SAFETY: precondition; five writable words; common precondition.
        tracks_result(unsafe { tmds_tracks_ghost(path.as_ptr(), out.as_mut_ptr()) })?;
        Ok(out)
    }

    pub fn tracks_race_medal(author: i32, ghosts: [u32; 3], race_time: i32) -> Result<i32, String> {
        let mut medal = 0;
        // SAFETY: three readable words, one writable int; common precondition.
        tracks_result(unsafe {
            tmds_tracks_race_medal(author, ghosts.as_ptr(), race_time, &mut medal)
        })?;
        Ok(medal)
    }

    pub fn tracks_author_time(author: i32) -> [i32; 3] {
        let mut out = [0; 3];
        // SAFETY: three writable ints; the sums wrap (MSVC, and -fwrapv elsewhere); common precondition.
        unsafe { tmds_tracks_author_time(author, out.as_mut_ptr()) };
        out
    }

    pub fn tracks_hud_digits(seconds: i32) -> [i32; 8] {
        let mut out = [0; 8];
        // SAFETY: eight writable ints; common precondition.
        unsafe { tmds_tracks_hud_digits(seconds, out.as_mut_ptr()) };
        out
    }

    // ---- M3 ----
    // Common precondition: the caller holds the game lock (`crate::lock::game`; the file table, the piece catalog, `raceSetup`,
    // `rotatedShapeGrid`, the name tables and the string pool are process-global in the glue).

    /// The game's `CollisionMesh`, opaque on this side.
    #[repr(C)]
    pub struct RawMesh {
        _private: [u8; 0],
    }

    /// The game's `MaterialProperties`, opaque on this side.
    #[repr(C)]
    pub struct RawProps {
        _private: [u8; 0],
    }

    /// The game's `TextTable`, opaque on this side.
    #[repr(C)]
    pub struct RawText {
        _private: [u8; 0],
    }

    /// `TmdsHzcInfo` in `cpp/hzc_harness.cpp`.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct HzcRawInfo {
        pub ret: i32,
        pub normals_calls: i32,
        pub grid_calls: i32,
        pub n_verts: u32,
        pub n_tris: u32,
        pub has_cells: i32,
        pub dims: [u32; 3],
        pub origin: [i32; 3],
        pub size: [i32; 3],
        pub n_links: u32,
        pub n_surfaces: u32,
        pub n_materials: u32,
    }

    // ---- M5 ----
    // Common precondition, order checks and exceptions: as for M4 above (`tmds_cars_fault` has the reason). The entries that
    // return NULL or nothing are `noexcept`.

    /// `TmdsCarsGears` in `cpp/cars_harness.cpp`.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct CarsRawGears {
        pub num_gears: i32,
        pub speed: [i32; 6],
        pub time: [i32; 6],
        pub reverse_speed: i32,
        pub reverse_time: i32,
        pub rpm_max: i32,
        pub rpm_full_engine_braking: i32,
        pub rpm_auto_upshift: i32,
        pub torque_engine_braking: i32,
    }

    /// `TmdsCarsGearbox`; index 6 is the reverse gear.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct CarsRawGearbox {
        pub gears: i32,
        pub ratio: [i32; 7],
        pub torque: [i32; 7],
        pub start_rpm: [i32; 7],
        pub downshift_rpm: [i32; 7],
        pub top_speed: i32,
    }

    /// `TmdsCarsPhysics`.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct CarsRawPhysics {
        pub gravity: i32,
        pub top_speed: i32,
        pub wheel_pos: [[i32; 3]; 4],
        pub radius: [i32; 4],
        pub visual_min: [i32; 4],
        pub visual_max: [i32; 4],
        pub travel: [i32; 4],
    }

    /// `TmdsCarsState`.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct CarsRawState {
        pub matrix: [i32; 12],
        pub body_roll: i32,
        pub steering: i32,
        pub rotation: [i32; 4],
        pub compression: [i32; 4],
        pub velocity: [i32; 3],
        pub angular_velocity: [i32; 3],
        pub touching: i32,
        pub collisions: i32,
    }

    /// `TmdsCarsParts` in `cpp/cars_internal.h`.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct CarsRawParts {
        pub given_wheels: [[i32; 12]; 4],
        pub given_hubs: [[i32; 12]; 4],
        pub wheel_calls: i32,
        pub hub_calls: i32,
        pub contact: [i32; 4],
        pub surface: [i32; 4],
        pub compression: [i32; 4],
        pub body: [i32; 12],
        pub shadow: [i32; 12],
        pub drawn_wheels: [[i32; 12]; 4],
        pub drawn_hubs: [[i32; 12]; 4],
        pub has_hubs: i32,
        pub body_visible: i32,
        pub shadow_visible: i32,
        pub wheels_visible: i32,
        pub hubs_visible: i32,
    }

    /// The live car's state for [`cars_live`].
    #[derive(Debug, Clone, Copy)]
    pub struct CarsLive {
        pub matrix: [i32; 12],
        pub body_roll: i32,
        pub steering: i32,
        pub rotation: [i32; 4],
        pub compression: [i32; 4],
        pub speed: i32,
    }

    fn cars_result(code: c_int) -> Result<(), String> {
        match code {
            0 => Ok(()),
            1 => {
                // SAFETY: a NUL-terminated string of the glue, copied at once; common precondition.
                let why = unsafe { c_bytes(tmds_cars_fault()) }.unwrap_or_default();
                Err(String::from_utf8_lossy(&why).into_owned())
            }
            _ => Err("a glue function was called out of order".into()),
        }
    }

    /// Deletes everything the car glue made.
    pub fn cars_end() {
        // SAFETY: the glue nulls what it frees; common precondition.
        unsafe { tmds_cars_end() }
    }

    pub fn cars_set_sine(pairs: &[i16; 4096 * 2]) {
        // SAFETY: the glue copies 8192 s16; common precondition.
        unsafe { tmds_cars_set_sine(pairs.as_ptr()) }
    }

    /// `config/vehicles` (0) or `config/SkinShop` (1), copied. Precondition: it passed `cars::gate`.
    pub fn cars_set_script(which: i32, chunk: &[u8]) -> Result<(), String> {
        let len = c_int::try_from(chunk.len()).map_err(|_| "2 GiB or more".to_owned())?;
        // SAFETY: `chunk` is valid for `len` bytes, which the glue copies; common precondition.
        cars_result(unsafe { tmds_cars_set_script(which, chunk.as_ptr(), len) })
    }

    /// `VehicleConfig::VehicleConfig` for the cars of `mask`, and the ground plane. Returns how many cars it kept.
    pub fn cars_begin(mask: i32, surface: i32) -> Result<i32, String> {
        // SAFETY: the script set passed the gate; common precondition.
        cars_result(unsafe { tmds_cars_begin(mask, surface) })?;
        // SAFETY: reads a size; common precondition.
        Ok(unsafe { tmds_cars_count() })
    }

    /// The numbers of a car's `CarParams` by the game's field name.
    pub fn cars_numbers(car: i32) -> Result<Vec<(String, i32)>, String> {
        let mut out = Vec::new();
        loop {
            let (mut name, mut value) = (std::ptr::null(), 0);
            // SAFETY: two writable outputs; the glue checks `car` and the index; common precondition.
            let code = unsafe { tmds_cars_number(car, out.len() as c_int, &mut name, &mut value) };
            if code == 2 && !out.is_empty() {
                return Ok(out);
            }
            cars_result(code)?;
            // SAFETY: a string literal of the glue.
            let name = unsafe { c_bytes(name) }.unwrap_or_default();
            out.push((String::from_utf8_lossy(&name).into_owned(), value));
        }
    }

    /// Vectors (front wheel, rear wheel, front and rear chassis corner), spring steering, gears, `getWheels`.
    #[allow(clippy::type_complexity)]
    pub fn cars_rest(car: i32) -> Result<([i32; 12], i32, CarsRawGears, [i32; 8]), String> {
        let (mut v, mut spring, mut gears, mut wheels) =
            ([0; 12], 0, CarsRawGears::default(), [0; 8]);
        // SAFETY: writable outputs of the sizes the glue fills; common precondition.
        cars_result(unsafe {
            tmds_cars_rest(
                car,
                v.as_mut_ptr(),
                &mut spring,
                &mut gears,
                wheels.as_mut_ptr(),
            )
        })?;
        Ok((v, spring, gears, wheels))
    }

    pub fn cars_surface(surface: i32) -> Result<[i32; 6], String> {
        let mut out = [0; 6];
        // SAFETY: six writable ints; the glue checks the index; common precondition.
        cars_result(unsafe { tmds_cars_surface(surface, out.as_mut_ptr()) })?;
        Ok(out)
    }

    /// Precondition: 1..=6 gears (the glue checks again).
    pub fn cars_gearbox(gears: &CarsRawGears) -> Result<CarsRawGearbox, String> {
        let mut out = CarsRawGearbox::default();
        // SAFETY: two valid structs of the glue's layout; common precondition.
        cars_result(unsafe { tmds_cars_gearbox(gears, &mut out) })?;
        Ok(out)
    }

    pub fn cars_torque(gear: i32, rpms: &[i32]) -> Result<Vec<i32>, String> {
        let n = c_int::try_from(rpms.len()).map_err(|_| "too many".to_owned())?;
        let mut out = vec![0; rpms.len()];
        // SAFETY: `n` readable and `n` writable ints; the glue checks the gear; common precondition.
        cars_result(unsafe { tmds_cars_torque(gear, rpms.as_ptr(), n, out.as_mut_ptr()) })?;
        Ok(out)
    }

    /// (rotation, speed, radius) per case.
    pub fn cars_spin(cases: &[[i32; 3]]) -> Result<Vec<i32>, String> {
        let n = c_int::try_from(cases.len()).map_err(|_| "too many".to_owned())?;
        let mut out = vec![0; cases.len()];
        // SAFETY: `n` x 3 readable and `n` writable ints; common precondition.
        cars_result(unsafe { tmds_cars_spin(cases.as_ptr().cast(), n, out.as_mut_ptr()) })?;
        Ok(out)
    }

    pub fn cars_car(
        environment: i32,
        skin: i32,
        far: bool,
        model_size: [i32; 3],
    ) -> Result<CarsRawPhysics, String> {
        let mut out = CarsRawPhysics::default();
        // SAFETY: three readable ints, a writable struct; the glue checks the car; common precondition.
        cars_result(unsafe {
            tmds_cars_car(environment, skin, far.into(), model_size.as_ptr(), &mut out)
        })?;
        Ok(out)
    }

    pub fn cars_set_skin(skin: i32) -> Result<(), String> {
        // SAFETY: the glue checks that there is a car; common precondition.
        cars_result(unsafe { tmds_cars_set_skin(skin) })
    }

    /// The car's visuals: model name; draw order, visible, shadow volume, body.
    pub fn cars_visuals() -> Vec<(Vec<u8>, [i32; 4])> {
        let mut out = Vec::new();
        loop {
            let mut v = [0; 4];
            // SAFETY: four writable ints; NULL ends the list; the string is copied at once; common precondition.
            match unsafe { c_bytes(tmds_cars_visual(out.len() as c_int, v.as_mut_ptr())) } {
                Some(name) => out.push((name, v)),
                None => return out,
            }
        }
    }

    /// The models `loadModel` or `keepModel` was asked for, in order.
    pub fn cars_loaded(kept: bool) -> Vec<Vec<u8>> {
        // SAFETY: NULL ends the list; each string is copied at once; common precondition.
        (0..)
            .map_while(|i| unsafe { c_bytes(tmds_cars_loaded(kept.into(), i)) })
            .collect()
    }

    /// Holders of the body's material; the shadow's direction.
    pub fn cars_material() -> Result<[i32; 4], String> {
        let mut out = [0; 4];
        // SAFETY: four writable ints; common precondition.
        cars_result(unsafe { tmds_cars_material(out.as_mut_ptr()) })?;
        Ok(out)
    }

    /// Precondition: `surface` is -1..=11.
    pub fn cars_on_surface(surface: i32) -> Result<[i32; 5], String> {
        let mut out = [0; 5];
        // SAFETY: five writable ints; common precondition.
        cars_result(unsafe { tmds_cars_on_surface(surface, out.as_mut_ptr()) })?;
        Ok(out)
    }

    /// Precondition: the lean is not `i32::MIN`, for which the game reads before its sine table.
    pub fn cars_live(p: &CarsLive) -> Result<(CarsRawState, CarsRawParts), String> {
        let (mut state, mut parts) = (CarsRawState::default(), CarsRawParts::default());
        // SAFETY: arrays of the sizes the glue reads, two writable structs of its layout; precondition; common precondition.
        cars_result(unsafe {
            tmds_cars_live(
                p.matrix.as_ptr(),
                p.body_roll,
                p.steering,
                p.rotation.as_ptr(),
                p.compression.as_ptr(),
                p.speed,
                &mut state,
                &mut parts,
            )
        })?;
        Ok((state, parts))
    }

    pub fn cars_put_down(matrix: [i32; 12]) -> Result<CarsRawState, String> {
        let mut state = CarsRawState::default();
        // SAFETY: twelve readable ints, a writable struct; common precondition.
        cars_result(unsafe { tmds_cars_put_down(matrix.as_ptr(), &mut state) })?;
        Ok(state)
    }

    pub fn cars_step() -> Result<(CarsRawState, CarsRawParts), String> {
        let (mut state, mut parts) = (CarsRawState::default(), CarsRawParts::default());
        // SAFETY: two writable structs; common precondition.
        cars_result(unsafe { tmds_cars_step(&mut state, &mut parts) })?;
        Ok((state, parts))
    }

    /// Precondition: neither angle is `i32::MIN` (as [`cars_live`]).
    pub fn cars_recorded(
        matrix: [i32; 12],
        body_roll: i32,
        steering: i32,
        wheel_angle: i32,
        packed: u32,
    ) -> Result<([i32; 18], CarsRawParts), String> {
        let (mut recorded, mut parts) = ([0; 18], CarsRawParts::default());
        // SAFETY: twelve readable and eighteen writable ints, a writable struct; precondition; common precondition.
        cars_result(unsafe {
            tmds_cars_recorded(
                matrix.as_ptr(),
                body_roll,
                steering,
                wheel_angle,
                packed,
                recorded.as_mut_ptr(),
                &mut parts,
            )
        })?;
        Ok((recorded, parts))
    }

    /// Precondition: the file passed `tracks::gate::ghost`.
    pub fn cars_ghost_open(file: &[u8]) -> Result<(), String> {
        let len = c_int::try_from(file.len()).map_err(|_| "2 GiB or more".to_owned())?;
        // SAFETY: valid for `len` bytes, read during the call only; precondition; common precondition.
        cars_result(unsafe { tmds_cars_ghost_open(file.as_ptr(), len) })
    }

    /// The next record. The glue refuses one that is not whole in the file.
    pub fn cars_ghost_step() -> Result<([i32; 18], CarsRawParts), String> {
        let (mut recorded, mut parts) = ([0; 18], CarsRawParts::default());
        // SAFETY: eighteen writable ints, a writable struct; common precondition.
        cars_result(unsafe { tmds_cars_ghost_step(recorded.as_mut_ptr(), &mut parts) })?;
        Ok((recorded, parts))
    }

    /// Loads the skin shop: its number of rows. Precondition: the script passed `cars::gate`.
    pub fn cars_shop() -> Result<i32, String> {
        let mut rows = 0;
        // SAFETY: a writable int; precondition; common precondition.
        cars_result(unsafe { tmds_cars_shop(&mut rows) })?;
        Ok(rows)
    }

    /// `unk_00`, price, car, notInShop, owned; the name.
    pub fn cars_shop_row(i: i32) -> Result<([i32; 5], Vec<u8>), String> {
        let (mut out, mut name) = ([0; 5], std::ptr::null());
        // SAFETY: writable outputs; the glue checks the index; common precondition.
        cars_result(unsafe { tmds_cars_shop_row(i, out.as_mut_ptr(), &mut name) })?;
        // SAFETY: the row's own string, copied at once.
        Ok((out, unsafe { c_bytes(name) }.unwrap_or_default()))
    }

    /// `None`: a new save's locks.
    pub fn cars_shop_locks(bits: Option<&[u8; 289]>) -> Result<(), String> {
        // SAFETY: 289 readable bytes, or NULL; read during the call only; common precondition.
        cars_result(unsafe { tmds_cars_shop_locks(bits.map_or(std::ptr::null(), |b| b.as_ptr())) })
    }

    pub fn cars_skin_locked(car: i32, skin: i32, cheats: u32) -> Result<i32, String> {
        let mut locked = 0;
        // SAFETY: a writable int; the glue checks car and skin; common precondition.
        cars_result(unsafe { tmds_cars_skin_locked(car, skin, cheats, &mut locked) })?;
        Ok(locked)
    }

    // ---- M6 ----
    // Common precondition, order checks and exceptions: as for M5 above (`tmds_ghosts_fault` has the reason).

    /// `TmdsGhostStep` in `cpp/ghosts_race.cpp`.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct GhostsRawStep {
        pub recorded: [i32; 18],
        pub packed: [i32; 12],
        pub velocity: [i32; 3],
        pub speed: i32,
        pub digit_cells: [i32; 3],
        pub digit_visible: [i32; 3],
        pub clock: i32,
        pub events: i32,
        pub checkpoints_passed: i32,
        pub laps_left: i32,
        pub finished: i32,
        pub skip_finish_line: i32,
    }

    /// `TmdsGhostSplit` in `cpp/ghosts_race.cpp`.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct GhostsRawSplit {
        pub number: i32,
        pub laps_left: i32,
        pub clock: i32,
        pub time_cells: [i32; 9],
        pub difference_cells: [i32; 9],
        pub time_shown: i32,
        pub difference_shown: i32,
        pub frames: i32,
    }

    /// What `CarRecording::loadFile` read.
    pub struct GhostsRawFile {
        /// finishTime, dataSize, lapCount, checkpointCount.
        pub words: [u32; 4],
        pub times: Vec<u32>,
        /// The frame data as far as the file held it.
        pub data: Vec<u8>,
    }

    fn ghosts_result(code: c_int) -> Result<(), String> {
        match code {
            0 => Ok(()),
            1 => {
                // SAFETY: a NUL-terminated string of the glue, copied at once; common precondition.
                let why = unsafe { c_bytes(tmds_ghosts_fault()) }.unwrap_or_default();
                Err(String::from_utf8_lossy(&why).into_owned())
            }
            _ => Err("a glue function was called out of order".into()),
        }
    }

    /// `n` items of the glue's, copied; none for a NULL or an `n` of 0 or less.
    ///
    /// SAFETY (callers): `p` is NULL or points at `n` initialised items that stay in place during this call.
    unsafe fn copied<T: Copy>(p: *const T, n: c_int) -> Vec<T> {
        match usize::try_from(n) {
            // SAFETY: see the function's contract.
            Ok(n) if n > 0 && !p.is_null() => unsafe { std::slice::from_raw_parts(p, n) }.to_vec(),
            _ => Vec::new(),
        }
    }

    /// Deletes the recording, the track and the recording under way.
    pub fn ghosts_end() {
        // SAFETY: the glue nulls what it frees; common precondition.
        unsafe { tmds_ghosts_end() }
    }

    /// `CarRecording::loadFile`: whether it read the file. Precondition: the file passed `tracks::gate::ghost`.
    pub fn ghosts_load(file: &[u8]) -> Result<bool, String> {
        let len = c_int::try_from(file.len()).map_err(|_| "2 GiB or more".to_owned())?;
        let mut loaded = 0;
        // SAFETY: valid for `len` bytes, read during the call only; precondition; common precondition.
        ghosts_result(unsafe { tmds_ghosts_load(file.as_ptr(), len, &mut loaded) })?;
        Ok(loaded != 0)
    }

    pub fn ghosts_header() -> Result<GhostsRawFile, String> {
        let mut words = [0; 4];
        let (mut times, mut data) = (std::ptr::null(), std::ptr::null());
        let (mut n, mut held) = (0, 0);
        // SAFETY: writable outputs; common precondition.
        ghosts_result(unsafe {
            tmds_ghosts_header(words.as_mut_ptr(), &mut times, &mut n, &mut data, &mut held)
        })?;
        // SAFETY: the recording's own table and buffer with their sizes (`held` bytes were read from the file), copied at once.
        let (times, data) = unsafe { (copied(times, n), copied(data, held)) };
        Ok(GhostsRawFile { words, times, data })
    }

    pub fn ghosts_time(checkpoint: u32, lap: u32) -> Result<u32, String> {
        let mut out = 0;
        // SAFETY: a writable word; common precondition.
        ghosts_result(unsafe { tmds_ghosts_time(checkpoint, lap, &mut out) })?;
        Ok(out)
    }

    /// `pieces`: id, checkpoint number. `triggers`: whether a checkpoint, its piece, the matrix. The glue checks the indices.
    pub fn ghosts_track(
        environment: i32,
        laps: i32,
        checkpoints: i32,
        pieces: &[[i32; 2]],
        start: i32,
        triggers: &[[i32; 14]],
    ) -> Result<(), String> {
        let count = |n: usize| c_int::try_from(n).map_err(|_| "too many".to_owned());
        let (np, nt) = (count(pieces.len())?, count(triggers.len())?);
        // SAFETY: both lists are readable for the counts given, and read during the call only; common precondition.
        ghosts_result(unsafe {
            tmds_ghosts_track(
                environment,
                laps,
                checkpoints,
                pieces.as_ptr().cast(),
                np,
                start,
                triggers.as_ptr().cast(),
                nt,
            )
        })
    }

    pub fn ghosts_restart(start: [i32; 12]) -> Result<(), String> {
        // SAFETY: twelve readable ints; common precondition.
        ghosts_result(unsafe { tmds_ghosts_restart(start.as_ptr()) })
    }

    /// The next record. The glue refuses one that is not whole in the file.
    pub fn ghosts_step() -> Result<GhostsRawStep, String> {
        let mut out = GhostsRawStep::default();
        // SAFETY: a writable struct; common precondition.
        ghosts_result(unsafe { tmds_ghosts_step(&mut out) })?;
        Ok(out)
    }

    /// Precondition: `size` is not 0 and can be allocated.
    pub fn ghosts_live_begin(start: [i32; 12], size: u32) -> Result<(), String> {
        // SAFETY: twelve readable ints; precondition; common precondition.
        ghosts_result(unsafe { tmds_ghosts_live_begin(start.as_ptr(), size) })
    }

    pub fn ghosts_live_start() -> Result<(), String> {
        // SAFETY: common precondition.
        ghosts_result(unsafe { tmds_ghosts_live_start() })
    }

    /// `error`: the glue's deliberate errors of a return, 0 for none.
    pub fn ghosts_live_step(
        after: [i32; 12],
        back: Option<[i32; 12]>,
        error: i32,
    ) -> Result<GhostsRawStep, String> {
        let mut out = GhostsRawStep::default();
        let back = back.as_ref().map_or(std::ptr::null(), |b| b.as_ptr());
        // SAFETY: twelve readable ints, twelve more or NULL, a writable struct; common precondition.
        ghosts_result(unsafe { tmds_ghosts_live_step(after.as_ptr(), back, error, &mut out) })?;
        Ok(out)
    }

    /// Point `i` the last step passed.
    pub fn ghosts_event(i: i32) -> Result<GhostsRawSplit, String> {
        let mut out = GhostsRawSplit::default();
        // SAFETY: a writable struct; the glue checks the index; common precondition.
        ghosts_result(unsafe { tmds_ghosts_event(i, &mut out) })?;
        Ok(out)
    }

    pub fn ghosts_split(
        number: i32,
        laps: i32,
        laps_left: i32,
        clock: i32,
    ) -> Result<GhostsRawSplit, String> {
        let mut out = GhostsRawSplit::default();
        // SAFETY: a writable struct; common precondition.
        ghosts_result(unsafe { tmds_ghosts_split(number, laps, laps_left, clock, &mut out) })?;
        Ok(out)
    }

    /// Precondition: a table of `laps` x `checkpoints` can be allocated.
    pub fn ghosts_write_begin(
        detail: bool,
        laps: u32,
        checkpoints: u32,
        size: u32,
    ) -> Result<(), String> {
        // SAFETY: precondition; common precondition.
        ghosts_result(unsafe { tmds_ghosts_write_begin(detail.into(), laps, checkpoints, size) })
    }

    /// One `writeFrame`: packedMatrix, steering, bodyRoll, the packed compressions, position.
    pub fn ghosts_write(
        matrix: [i32; 12],
        steering: i32,
        body_roll: i32,
        compression: [i32; 4],
    ) -> Result<[i32; 16], String> {
        let mut out = [0; 16];
        // SAFETY: twelve and four readable ints, sixteen writable ones; common precondition.
        ghosts_result(unsafe {
            tmds_ghosts_write(
                matrix.as_ptr(),
                steering,
                body_roll,
                compression.as_ptr(),
                out.as_mut_ptr(),
            )
        })?;
        Ok(out)
    }

    /// The bytes written so far, and the checkpoint table.
    pub fn ghosts_written() -> Result<(Vec<u8>, Vec<u32>), String> {
        let (mut data, mut times) = (std::ptr::null(), std::ptr::null());
        let (mut len, mut n) = (0, 0);
        // SAFETY: writable outputs; common precondition.
        ghosts_result(unsafe { tmds_ghosts_written(&mut data, &mut len, &mut times, &mut n) })?;
        // SAFETY: the writer's own buffer up to its position, and its table, copied at once.
        Ok(unsafe { (copied(data, len), copied(times, n)) })
    }

    pub fn ghosts_set_time(checkpoint: u32, lap: u32, time: u32) -> Result<(), String> {
        // SAFETY: plain numbers; common precondition.
        ghosts_result(unsafe { tmds_ghosts_set_time(checkpoint, lap, time) })
    }

    // ---- M7 ----
    // Common precondition: the caller holds the game lock (`crate::lock::game`). Entry points that return a status (read with
    // `ui_result`) check their input and their order themselves and catch every C++ exception; the others are `noexcept`. What
    // the glue cannot check is stated on each function. Bytes and strings are read during the call only.

    /// `TmdsUiScreen` in `cpp/ui_pictures.cpp`.
    #[repr(C)]
    pub struct UiRawScreen {
        pub eight_bit: i32,
        pub width: i32,
        pub height: i32,
        pub byte_size: i32,
        pub word_entries: i32,
        pub entry_count: i32,
        pub entries: [u16; 0x400],
        pub offset_x: i32,
        pub offset_y: i32,
        pub places: [[i32; 3]; 24 * 32],
        pub palette_slots: [i32; 16],
        pub pixels: [u16; 192 * 256],
    }

    /// `TmdsUiObjects` in `cpp/ui_pictures.cpp`.
    #[repr(C)]
    pub struct UiRawObjects {
        pub culled: i32,
        pub count: i32,
        pub entries: i32,
        pub vram_offset: i32,
        pub source: i32,
        pub size: i32,
        pub attributes: [[u16; 3]; 128],
    }

    /// `TmdsUiSound` in `cpp/ui_sound.cpp`.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct UiRawSound {
        pub archive: i32,
        pub sequence: i32,
        pub bank: i32,
        pub volume: i32,
        pub parameters: [i32; 4],
        pub commands: i32,
        pub available: i32,
    }

    /// `TmdsUiInstrument` in `cpp/ui_sound.cpp`.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct UiRawInstrument {
        pub kind: i32,
        pub wave: [i32; 2],
        pub root_note: i32,
        pub envelope: [i32; 4],
        pub pan: i32,
        pub wave_archive: i32,
        pub offset: i32,
        pub format: i32,
        pub looped: i32,
        pub rate: i32,
        pub timer: i32,
        pub loop_start: i32,
        pub loop_length: i32,
    }

    /// Why an M7 entry point did nothing.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum UiFailure {
        /// The glue does not give this input to game code.
        Refused(String),
        Fault(String),
    }

    fn ui_result(code: c_int) -> Result<(), UiFailure> {
        if code == 0 {
            return Ok(());
        }
        // SAFETY: a NUL-terminated string of the glue, copied at once; common precondition.
        let why = unsafe { c_bytes(tmds_ui_fault()) }.unwrap_or_default();
        let why = String::from_utf8_lossy(&why).into_owned();
        Err(match code {
            1 => UiFailure::Fault(why),
            3 => UiFailure::Refused(why),
            _ => UiFailure::Fault("a glue function was called out of order".into()),
        })
    }

    fn ui_int(n: usize) -> Result<c_int, UiFailure> {
        c_int::try_from(n).map_err(|_| UiFailure::Refused("2 GiB or more".into()))
    }

    pub fn ui_text_end() {
        // SAFETY: the glue nulls what it frees; common precondition.
        unsafe { tmds_ui_text_end() }
    }

    /// Precondition: the chunk passed the Lua gate and `ui::gate::fonts`.
    pub fn ui_text_load(chunk: &[u8]) -> Result<(), UiFailure> {
        // SAFETY: valid for its length; precondition; common precondition.
        ui_result(unsafe { tmds_ui_text_load(chunk.as_ptr(), ui_int(chunk.len())?) })
    }

    pub fn ui_text_font_new(
        line_height: i32,
        space: i32,
        upper: bool,
        widths: &[u8; 256],
        cells: &[u8; 256],
    ) -> Result<(), UiFailure> {
        // SAFETY: two readable tables of 256 bytes; common precondition.
        ui_result(unsafe {
            tmds_ui_text_font_new(
                line_height,
                space,
                upper.into(),
                widths.as_ptr(),
                cells.as_ptr(),
            )
        })
    }

    /// Line height, advances, cells, resource name.
    #[allow(clippy::type_complexity)]
    pub fn ui_text_font(font: usize) -> Result<(i32, [u8; 256], [u8; 256], Vec<u8>), UiFailure> {
        let (mut widths, mut cells) = ([0; 256], [0; 256]);
        let (mut height, mut name) = (0, std::ptr::null());
        // SAFETY: writable outputs of the sizes the glue writes; common precondition.
        ui_result(unsafe {
            tmds_ui_text_font(
                ui_int(font)?,
                widths.as_mut_ptr(),
                cells.as_mut_ptr(),
                &mut height,
                &mut name,
            )
        })?;
        // SAFETY: the name table's string, copied at once.
        let name = unsafe { c_bytes(name) }.unwrap_or_default();
        Ok((height, widths, cells, name))
    }

    /// `numbers`: x, y, halign, valign, width. The size, and cell, x and y of each glyph.
    #[allow(clippy::type_complexity)]
    pub fn ui_text_layout(
        font: usize,
        text: &CStr,
        numbers: [i32; 5],
    ) -> Result<([i32; 2], Vec<[i32; 3]>), UiFailure> {
        let [x, y, halign, valign, width] = numbers;
        let (mut size, mut glyphs, mut count) = ([0; 2], std::ptr::null(), 0);
        // SAFETY: a NUL-terminated text, writable outputs; common precondition.
        ui_result(unsafe {
            tmds_ui_text_layout(
                ui_int(font)?,
                text.as_ptr(),
                x,
                y,
                halign,
                valign,
                width,
                size.as_mut_ptr(),
                &mut glyphs,
                &mut count,
            )
        })?;
        // SAFETY: the glue's list with its count, copied at once.
        Ok((size, unsafe { copied(glyphs, count) }))
    }

    pub fn ui_text_width(font: usize, text: &CStr) -> Result<i32, UiFailure> {
        let mut width = 0;
        // SAFETY: a NUL-terminated text, a writable int; common precondition.
        ui_result(unsafe { tmds_ui_text_width(ui_int(font)?, text.as_ptr(), &mut width) })?;
        Ok(width)
    }

    /// The cells in the five places, and the files of the pictures and of their colours.
    #[allow(clippy::type_complexity)]
    pub fn ui_text_piece_bar(
        environment: i32,
        pieces: &[i32],
        scroll: i32,
    ) -> Result<([i32; 5], Vec<u8>, Vec<u8>), UiFailure> {
        let count = ui_int(pieces.len())?;
        let mut cells = [0; 5];
        let (mut pictures, mut colours) = (std::ptr::null(), std::ptr::null());
        // SAFETY: `count` readable ints, writable outputs; the glue checks the numbers; common precondition.
        ui_result(unsafe {
            tmds_ui_text_piece_bar(
                environment,
                pieces.as_ptr(),
                count,
                scroll,
                cells.as_mut_ptr(),
                &mut pictures,
                &mut colours,
            )
        })?;
        // SAFETY: two of the game's string literals, copied.
        let names = unsafe { (c_bytes(pictures), c_bytes(colours)) };
        Ok((
            cells,
            names.0.unwrap_or_default(),
            names.1.unwrap_or_default(),
        ))
    }

    pub fn ui_pictures_end() {
        // SAFETY: the glue nulls what it frees; common precondition.
        unsafe { tmds_ui_pictures_end() }
    }

    pub fn ui_pictures_file(path: &CStr, data: &[u8]) -> Result<(), UiFailure> {
        let len = ui_int(data.len())?;
        // SAFETY: valid for its length, and copied; common precondition.
        ui_result(unsafe { tmds_ui_pictures_file(path.as_ptr(), data.as_ptr(), len) })
    }

    pub fn ui_pictures_screen(
        language: &CStr,
        name: &CStr,
        x: i32,
        y: i32,
    ) -> Result<Box<UiRawScreen>, UiFailure> {
        // SAFETY: a struct of integers, for which all zeros is a value.
        let mut out: Box<UiRawScreen> = Box::new(unsafe { std::mem::zeroed() });
        // SAFETY: NUL-terminated strings, a writable struct; common precondition.
        ui_result(unsafe {
            tmds_ui_pictures_screen(language.as_ptr(), name.as_ptr(), x, y, &mut *out)
        })?;
        Ok(out)
    }

    pub fn ui_pictures_sprites(cells: &[u8], chars: &[u8]) -> Result<usize, UiFailure> {
        let (cells_len, chars_len) = (ui_int(cells.len())?, ui_int(chars.len())?);
        let mut count = 0;
        // SAFETY: both valid for their lengths, and copied; a writable int; common precondition.
        ui_result(unsafe {
            tmds_ui_pictures_sprites(
                cells.as_ptr(),
                cells_len,
                chars.as_ptr(),
                chars_len,
                &mut count,
            )
        })?;
        Ok(usize::try_from(count).unwrap_or(0))
    }

    /// `numbers`: x, y, depth, palette offset, the shift of the character numbers, the slot in the OBJ memory.
    pub fn ui_pictures_objects(cell: usize, numbers: [i32; 6]) -> Result<UiRawObjects, UiFailure> {
        let [x, y, depth, palette, shift, slot] = numbers;
        // SAFETY: a struct of integers, for which all zeros is a value.
        let mut out: UiRawObjects = unsafe { std::mem::zeroed() };
        // SAFETY: a writable struct; common precondition.
        ui_result(unsafe {
            tmds_ui_pictures_objects(ui_int(cell)?, x, y, depth, palette, shift, slot, &mut out)
        })?;
        Ok(out)
    }

    pub fn ui_pictures_draw(
        cell: usize,
        object: Option<usize>,
        at: (i32, i32),
        row: i32,
        clear: bool,
    ) -> Result<(), UiFailure> {
        let object = object.map_or(Ok(-1), ui_int)?;
        // SAFETY: plain numbers, which the glue checks; common precondition.
        ui_result(unsafe {
            tmds_ui_pictures_draw(ui_int(cell)?, object, at.0, at.1, row, clear.into())
        })
    }

    pub fn ui_pictures_bitmap() -> Vec<u8> {
        let mut out = vec![0; 256 * 192];
        // SAFETY: 256 x 192 writable bytes; common precondition.
        unsafe { tmds_ui_pictures_bitmap(out.as_mut_ptr()) };
        out
    }

    pub fn ui_sound_end() {
        // SAFETY: the glue nulls what it frees; common precondition.
        unsafe { tmds_ui_sound_end() }
    }

    pub fn ui_sound_open(archive: &[u8]) -> Result<(), UiFailure> {
        // SAFETY: valid for its length, and copied; common precondition.
        ui_result(unsafe { tmds_ui_sound_open(archive.as_ptr(), ui_int(archive.len())?) })
    }

    /// A whole list: name, number, place in the archive.
    pub fn ui_sound_names(list: i32) -> Result<Vec<(Vec<u8>, i32, i32)>, UiFailure> {
        let mut out = Vec::new();
        loop {
            let (mut name, mut number, mut sequence) = (std::ptr::null(), 0, 0);
            let i = ui_int(out.len())?;
            // SAFETY: writable outputs; common precondition.
            let code =
                unsafe { tmds_ui_sound_name(list, i, &mut name, &mut number, &mut sequence) };
            if code == 2 {
                return Ok(out);
            }
            ui_result(code)?;
            // SAFETY: the name table's string, copied at once.
            let name = unsafe { c_bytes(name) }.unwrap_or_default();
            out.push((name, number, sequence));
        }
    }

    pub fn ui_sound_load(name: &CStr) -> Result<(), UiFailure> {
        // SAFETY: a NUL-terminated string; common precondition.
        ui_result(unsafe { tmds_ui_sound_load(name.as_ptr()) })
    }

    pub fn ui_sound_situation(kind: i32, environment: i32, skin: i32) -> Result<(), UiFailure> {
        // SAFETY: plain numbers, which the glue checks; common precondition.
        ui_result(unsafe { tmds_ui_sound_situation(kind, environment, skin) })
    }

    pub fn ui_sound_started() -> Result<(i32, UiRawSound), UiFailure> {
        let (mut kind, mut out) = (0, UiRawSound::default());
        // SAFETY: writable outputs; common precondition.
        ui_result(unsafe { tmds_ui_sound_started(&mut kind, &mut out) })?;
        Ok((kind, out))
    }

    pub fn ui_sound_play(name: &CStr, music: bool) -> Result<(), UiFailure> {
        // SAFETY: a NUL-terminated string; common precondition.
        ui_result(unsafe { tmds_ui_sound_play(name.as_ptr(), music.into()) })
    }

    pub fn ui_sound_banks() -> Result<Vec<i32>, UiFailure> {
        let (mut banks, mut count) = (std::ptr::null(), 0);
        // SAFETY: writable outputs; common precondition.
        ui_result(unsafe { tmds_ui_sound_banks(&mut banks, &mut count) })?;
        // SAFETY: the glue's list with its count, copied at once.
        Ok(unsafe { copied(banks, count) })
    }

    pub fn ui_sound_instrument(
        bank: i32,
        program: i32,
        key: i32,
    ) -> Result<Option<UiRawInstrument>, UiFailure> {
        let mut out = UiRawInstrument::default();
        // SAFETY: a writable struct; the glue checks the numbers; common precondition.
        let code = unsafe { tmds_ui_sound_instrument(bank, program, key, &mut out) };
        if code == 2 {
            return Ok(None);
        }
        ui_result(code)?;
        Ok(Some(out))
    }

    pub fn ui_sound_clock() -> i32 {
        // SAFETY: returns a constant.
        unsafe { tmds_ui_sound_clock() }
    }

    /// Precondition: a pitch the game's loops get through in good time.
    pub fn ui_sound_timer(timer: i32, pitch: i32) -> u16 {
        // SAFETY: plain numbers; common precondition.
        unsafe { tmds_ui_sound_timer(timer, pitch) as u16 }
    }

    /// The sum in tenths of a decibel, and the volume register. Precondition: at most 16 values.
    pub fn ui_sound_volume(values: &[u8]) -> (i32, u16) {
        let mut decibel = 0;
        // SAFETY: valid for its (small) length, a writable int; common precondition.
        let register =
            unsafe { tmds_ui_sound_volume(values.as_ptr(), values.len() as c_int, &mut decibel) };
        (decibel, register as u16)
    }

    /// `TmdsTextHeader` in `cpp/strings_harness.cpp`.
    #[repr(C)]
    #[derive(Debug, Clone, Copy)]
    pub struct TextRawHeader {
        pub region: i32,
        pub language: i32,
        pub loaded_part: i32,
        pub loaded_language: i32,
        pub part_sizes: [u32; 3],
        pub part_counts: [u32; 3],
        pub bucket_offsets: [u16; 256],
        pub bucket_first_ids: [u16; 256],
    }

    /// Bytes of a NUL-terminated string the glue returned, copied (`None` for NULL).
    ///
    /// SAFETY (callers): `p` is NULL or points at a NUL-terminated string that stays valid during this call.
    unsafe fn c_bytes(p: *const c_char) -> Option<Vec<u8>> {
        if p.is_null() {
            None
        } else {
            // SAFETY: see the function's contract.
            Some(unsafe { CStr::from_ptr(p) }.to_bytes().to_vec())
        }
    }

    /// Forgets every registered file and the logs.
    pub fn m3_fs_reset() {
        // SAFETY: clears the glue's own vectors; common precondition (lock).
        unsafe { tmds_m3_fs_reset() }
    }

    /// Registers a file under `path`.
    ///
    /// Precondition: `data` stays alive and unmoved until the next [`m3_fs_reset`] (the glue keeps the pointer; the
    /// caller, `m3::Files`, owns the bytes and resets on drop), and `data.len()` fits an `int` (checked here).
    pub fn m3_fs_add(path: &CStr, data: &[u8]) -> Option<i32> {
        let len = c_int::try_from(data.len()).ok()?;
        // SAFETY: `path` is NUL-terminated (copied by the glue); `data` is valid for `len` bytes for as long as the
        // precondition says; common precondition.
        Some(unsafe { tmds_m3_fs_add(path.as_ptr(), data.as_ptr(), len) })
    }

    /// Every open the game code made since the last reset/clear: (path as asked, file index or −1).
    pub fn m3_fs_opens() -> Vec<(Vec<u8>, i32)> {
        // SAFETY: indices below the count the glue reports; the returned string lives until the logs change, and
        // is copied at once; common precondition.
        unsafe {
            (0..tmds_m3_fs_open_count())
                .map(|i| {
                    let mut file = 0;
                    let p = tmds_m3_fs_open_path(i, &mut file);
                    (c_bytes(p).unwrap_or_default(), file)
                })
                .collect()
        }
    }

    /// Every read since the last reset/clear: [file, offset, requested, returned].
    pub fn m3_fs_reads() -> Vec<[i32; 4]> {
        // SAFETY: indices below the count; four live out-ints; common precondition.
        unsafe {
            (0..tmds_m3_fs_read_count())
                .map(|i| {
                    let mut r = [0i32; 4];
                    let [a, b, c, d] = &mut r;
                    tmds_m3_fs_read(i, a, b, c, d);
                    r
                })
                .collect()
        }
    }

    /// Number of shapes the game's `TrackPieceCatalog` constructor made.
    pub fn pieces_shape_count() -> usize {
        // SAFETY: constructs the catalog once (game code, no input); common precondition.
        usize::try_from(unsafe { tmds_pieces_shape_count() }).unwrap_or(0)
    }

    /// Shape `i`: (id, [sx, sy, sz, unk_0b], grid bytes). Precondition: `i < pieces_shape_count()`.
    pub fn pieces_shape(i: usize) -> (i32, [u8; 4], Vec<u8>) {
        let (mut id, mut size, mut grid, mut len) = (0, [0u8; 4], [0u8; 0x100], 0);
        let i = c_int::try_from(i).unwrap_or(c_int::MAX);
        // SAFETY: `i` is in range (precondition); `size` has 4 and `grid` 0x100 writable bytes (the glue copies only
        // when the grid fits); common precondition.
        unsafe { tmds_pieces_shape(i, &mut id, size.as_mut_ptr(), grid.as_mut_ptr(), &mut len) };
        let len = usize::try_from(len).unwrap_or(0);
        let grid = grid.get(..len).map(<[u8]>::to_vec).unwrap_or_default();
        (id, size, grid)
    }

    /// `getShape(shape_id)->id`.
    pub fn pieces_get_shape(shape_id: i32) -> i32 {
        // SAFETY: getShape returns a shape for every id (shape 0 as fallback); common precondition.
        unsafe { tmds_pieces_get_shape(shape_id) }
    }

    /// `rotateShapeGrid(rot, shapes[i])`. Preconditions: `i < pieces_shape_count()`, `rot` in 0..=3, and the
    /// shape's grid is at most 0xFC bytes (the game's buffer; checked by the caller from [`pieces_shape`]).
    pub fn pieces_rotate(i: usize, rot: u8, len: usize) -> Vec<u8> {
        let mut out = vec![0u8; 0xFC];
        let i = c_int::try_from(i).unwrap_or(c_int::MAX);
        // SAFETY: preconditions; `out` has 0xFC writable bytes and the glue copies sx*sy*sz <= 0xFC of them.
        unsafe { tmds_pieces_rotate(i, c_int::from(rot), out.as_mut_ptr()) };
        out.truncate(len);
        out
    }

    /// Predicate `which` (0..=3) with `raceSetup->environment = env` on a piece with id `piece`, or NULL.
    pub fn pieces_predicate(which: u8, env: i32, piece: Option<i32>) -> i32 {
        // SAFETY: the predicates read only the piece's id (a live local in the glue) and the glue's raceSetup.
        unsafe {
            tmds_pieces_predicate(
                c_int::from(which),
                env,
                c_int::from(piece.is_some()),
                piece.unwrap_or(0),
            )
        }
    }

    /// `s_off_NN`. Precondition: `nn < 14`.
    pub fn pieces_offset_table(nn: u8) -> [i32; 12] {
        let mut out = [0i32; 12];
        // SAFETY: `nn` indexes the glue's 14-entry table (precondition); 12 writable ints.
        unsafe { tmds_pieces_offset_table(c_int::from(nn), out.as_mut_ptr()) };
        out
    }

    /// `trackPieceUpdateTransform` at position 0: (translation, [marker calls, centre calls]). Precondition: `rot`
    /// in 0..=3 (the function indexes the four-entry `s_off_*` tables with it).
    pub fn pieces_update_transform(shape_id: i32, rot: u8) -> ([i32; 3], [i32; 2]) {
        let (mut t, mut calls) = ([0i32; 3], [0i32; 2]);
        // SAFETY: precondition; getShape always returns a shape; 3 and 2 writable ints; common precondition.
        unsafe {
            tmds_pieces_update_transform(
                shape_id,
                c_int::from(rot),
                t.as_mut_ptr(),
                calls.as_mut_ptr(),
            )
        };
        (t, calls)
    }

    /// The game's floats, bools and strings of one `MaterialProperties`: (name, value) each.
    pub type RawPropsOut = (
        Vec<(Option<Vec<u8>>, i32)>,
        Vec<(Option<Vec<u8>>, i32)>,
        Vec<(Option<Vec<u8>>, Vec<u8>)>,
    );

    /// SAFETY (callers): `p` is a live `MaterialProperties` from the glue; common precondition.
    unsafe fn read_props(p: *mut RawProps) -> RawPropsOut {
        let mut out: RawPropsOut = Default::default();
        // SAFETY: indices below the counts the glue reports for this object; the returned strings live while it
        // does and are copied at once.
        unsafe {
            for kind in 0..2 {
                for j in 0..tmds_hzc_props_count(p, kind) {
                    let mut v = 0;
                    let name = c_bytes(tmds_hzc_props_entry(p, kind, j, &mut v));
                    if kind == 0 {
                        out.0.push((name, v));
                    } else {
                        out.1.push((name, v));
                    }
                }
            }
            for j in 0..tmds_hzc_props_count(p, 2) {
                let mut v = 0;
                let name = c_bytes(tmds_hzc_props_entry(p, 2, j, &mut v));
                let mut len = 0usize;
                let s = tmds_hzc_props_string(p, j, &mut len);
                let value = if s.is_null() || len == 0 {
                    Vec::new()
                } else {
                    std::slice::from_raw_parts(s.cast::<u8>(), len).to_vec()
                };
                out.2.push((name, value));
            }
        }
        out
    }

    /// Whether `(fx32)(atof(value) * 4096.0 + 0.5)`, as `parseMaterialValues` computes it with the host's `atof`, is
    /// defined (finite, within `s32`). No precondition beyond `value` being NUL-terminated.
    pub fn hzc_float_in_range(value: &CStr) -> bool {
        // SAFETY: atof reads `value` up to its NUL; no shared state.
        unsafe { tmds_hzc_float_in_range(value.as_ptr()) != 0 }
    }

    /// The game's `parseMaterialValues` on `s` alone. Precondition (checked by `m3::hzc::check_values_with` with the
    /// float gate): none of the three malformed forms of `docs/formats/hzc.md` 6.1 occurs in `s` (the game's code
    /// would read out of bounds), and every `float` value converts to `fx32` defined ([`hzc_float_in_range`]).
    pub fn hzc_parse_values(s: &CStr) -> RawPropsOut {
        // SAFETY: `s` is NUL-terminated and well-formed (precondition); the glue allocates the result, we read it
        // and free it exactly once; common precondition.
        unsafe {
            let p = tmds_hzc_props_parse(s.as_ptr());
            let out = read_props(p);
            tmds_hzc_props_free(p);
            out
        }
    }

    /// Owns a game `CollisionMesh` made by the glue (the game's constructor).
    pub struct Mesh(NonNull<RawMesh>);

    impl Mesh {
        pub fn new() -> Option<Self> {
            // SAFETY: the game's constructor, no input; common precondition.
            NonNull::new(unsafe { tmds_hzc_new() }).map(Self)
        }

        /// `CollisionMesh::load(name)`.
        ///
        /// Precondition (checked by `m3::hzc::check_file_with` with the float gate, and `check_name`): `name` is at
        /// least 4 bytes long, at least 5 when it ends in `_dup`; the registered file it names (if any) holds a
        /// header with nonzero vertex and triangle counts, every count's bytes in the file, `nCells` equal to the
        /// (non-overflowing) product of `dims` and `nLinks` nonzero when there is a grid, and material value strings
        /// without the malformed forms and with every `float` value in range; and the mesh is fresh (load is called
        /// once).
        pub fn load(&self, name: &CStr) -> i32 {
            // SAFETY: precondition; the game's reads go through the glue's bounded streams.
            unsafe { tmds_hzc_load(self.0.as_ptr(), name.as_ptr()) }
        }

        pub fn info(&self, ret: i32) -> HzcRawInfo {
            let mut out = HzcRawInfo::default();
            // SAFETY: live mesh; `out` is a live struct of the glue's layout.
            unsafe { tmds_hzc_info(self.0.as_ptr(), ret, &mut out) };
            out
        }

        /// Copies `n` items of `width` elements from a glue pointer into a Vec (empty for NULL).
        ///
        /// SAFETY (callers): `p` is NULL or valid for `n * width` reads of `T`.
        unsafe fn copy<T: Copy>(p: *const T, n: usize) -> Vec<T> {
            if p.is_null() || n == 0 {
                Vec::new()
            } else {
                // SAFETY: see the function's contract.
                unsafe { std::slice::from_raw_parts(p, n) }.to_vec()
            }
        }

        /// The vertices; `info.n_verts` of them.
        pub fn vertices(&self, info: &HzcRawInfo) -> Vec<i32> {
            // SAFETY: the vector holds n_verts 12-byte vertices (three ints each, static_assert in the glue).
            unsafe {
                Self::copy(
                    tmds_hzc_vertices(self.0.as_ptr()),
                    info.n_verts as usize * 3,
                )
            }
        }

        pub fn triangles(&self, info: &HzcRawInfo) -> Vec<u16> {
            // SAFETY: n_tris 6-byte triangles (three u16 each).
            unsafe {
                Self::copy(
                    tmds_hzc_triangles(self.0.as_ptr()),
                    info.n_tris as usize * 3,
                )
            }
        }

        /// The cells: as many as the product of `dims`. Precondition: `nCells` equalled that product (the load
        /// precondition), so the game allocated that many. A product that overflows `usize` (which the load gate
        /// refuses) copies nothing.
        pub fn cells(&self, info: &HzcRawInfo) -> Vec<u16> {
            let n = info
                .dims
                .iter()
                .try_fold(1usize, |p, &d| p.checked_mul(usize::try_from(d).ok()?))
                .unwrap_or(0);
            // SAFETY: precondition: `cells` is NULL or `new u16[n]`.
            unsafe {
                Self::copy(
                    tmds_hzc_cells(self.0.as_ptr()),
                    if info.has_cells != 0 { n } else { 0 },
                )
            }
        }

        pub fn links(&self, info: &HzcRawInfo) -> Vec<u16> {
            // SAFETY: n_links 4-byte links (two u16 each).
            unsafe { Self::copy(tmds_hzc_links(self.0.as_ptr()), info.n_links as usize * 2) }
        }

        pub fn surfaces(&self, info: &HzcRawInfo) -> Vec<i16> {
            // SAFETY: n_surfaces s16.
            unsafe { Self::copy(tmds_hzc_surfaces(self.0.as_ptr()), info.n_surfaces as usize) }
        }

        /// Material `i`'s name and properties. Precondition: `i < info.n_materials`.
        pub fn material(&self, i: u32) -> (Option<Vec<u8>>, Option<RawPropsOut>) {
            // SAFETY: `i` in range; the name lives in the game's string pool while the mesh holds it and is copied at
            // once; the properties object is live while the mesh is.
            unsafe {
                let name = c_bytes(tmds_hzc_material_name(self.0.as_ptr(), i));
                let p = tmds_hzc_material_props(self.0.as_ptr(), i);
                let props = (!p.is_null()).then(|| read_props(p));
                (name, props)
            }
        }
    }

    impl Drop for Mesh {
        fn drop(&mut self) {
            // SAFETY: from tmds_hzc_new, freed exactly once (the game's destructor); the owner holds the lock.
            unsafe { tmds_hzc_free(self.0.as_ptr()) }
        }
    }

    /// The game's `textNameHash`. `name` is NUL-terminated.
    pub fn text_name_hash(name: &CStr) -> u32 {
        // SAFETY: reads `name` up to its NUL.
        unsafe { tmds_text_name_hash(name.as_ptr()) }
    }

    /// The game's `textNameEquals(candidate, name)`. Precondition: `name` holds a NUL followed by at least
    /// `candidate`'s length in NUL bytes (the comparison may run past the query's NUL while the candidate goes on;
    /// it stops at the candidate's NUL at the latest).
    pub fn text_name_equals(candidate: &CStr, name: &[u8]) -> bool {
        debug_assert!(name.len() > candidate.to_bytes().len());
        // SAFETY: the candidate is NUL-terminated; the query is read at most candidate-length + 1 bytes (precondition).
        unsafe { tmds_text_name_equals(candidate.as_ptr(), name.as_ptr().cast()) != 0 }
    }

    /// Owns a game `TextTable` made by the glue.
    pub struct Text(NonNull<RawText>);

    impl Text {
        /// The game's constructor and `loadTokens(region)`.
        ///
        /// Precondition (checked by `m3::strings::check_tokens`): the registered `strings/Main/tokens.dat` is at
        /// least 0x212 bytes; its blob is at most 0xFFFF bytes and a sequence of records (part byte, name, NUL);
        /// every bucket boundary is a record boundary; part bytes are 0..2 and each part's record count equals its
        /// `partCounts`.
        pub fn new(region: i32) -> Option<Self> {
            // SAFETY: precondition (loadTokens' walk ends on every bucket boundary inside the blob).
            NonNull::new(unsafe { tmds_text_new(region) }).map(Self)
        }

        pub fn header(&self) -> TextRawHeader {
            let mut out = TextRawHeader {
                region: 0,
                language: 0,
                loaded_part: 0,
                loaded_language: 0,
                part_sizes: [0; 3],
                part_counts: [0; 3],
                bucket_offsets: [0; 256],
                bucket_first_ids: [0; 256],
            };
            // SAFETY: live table; `out` is a live struct of the glue's layout.
            unsafe { tmds_text_header(self.0.as_ptr(), &mut out) };
            out
        }

        /// `textTableSetLanguage` + `textTableLoad`. Precondition (checked by `m3::strings`): `language` in 0..=5,
        /// `part` in 0..=2, nothing loaded, and the texts the game will read from the two `.str` files fit the
        /// buffer it allocates (`partSizes[0] + partSizes[part]` in `u32` without wrapping, or `partSizes[0]` for
        /// part 0), which is at most `m3::strings::MAX_TEXT_BUFFER` bytes (no `bad_alloc` across the glue).
        pub fn load(&self, language: i32, part: i32) {
            // SAFETY: precondition.
            unsafe { tmds_text_load(self.0.as_ptr(), language, part) }
        }

        /// `textTableUnload`. Precondition: something is loaded.
        pub fn unload(&self) {
            // SAFETY: precondition (the buffer it frees exists).
            unsafe { tmds_text_unload(self.0.as_ptr()) }
        }

        /// `textTableFindId(name)`. Precondition (checked by `m3::strings`): `name` is NUL-terminated and followed by
        /// at least as many NUL bytes as the longest name in the blob (the game's comparison may read past the
        /// query's NUL), and the game's walk from the name's bucket stops (at a match or at a record of another
        /// hash) before it runs out of records, or the name is empty.
        pub fn find_id(&self, name: &[u8]) -> i32 {
            // SAFETY: precondition.
            unsafe { tmds_text_find_id(self.0.as_ptr(), name.as_ptr().cast()) }
        }

        /// `textTableGetText(id)`. Precondition: `id` is −1 or below the number of records.
        pub fn get_text(&self, id: i32) -> Vec<u8> {
            // SAFETY: precondition; the result is "" or a NUL-terminated text in the game's buffer, copied at once.
            unsafe { c_bytes(tmds_text_get_text(self.0.as_ptr(), id)) }.unwrap_or_default()
        }
    }

    impl Drop for Text {
        fn drop(&mut self) {
            // SAFETY: from tmds_text_new, freed exactly once (with what the game allocated in it).
            unsafe { tmds_text_free(self.0.as_ptr()) }
        }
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
    // dictionary's entry count. The callers also hold the game lock: the recorder, the draw state and the divider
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
