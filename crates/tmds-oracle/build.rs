//! Compiles selected game sources from a local decompilation checkout for the host.
//!
//! With `TMDS_DECOMP_DIR` unset (CI, or anyone without the decompilation) nothing is compiled: the crate still
//! builds, prints a warning, and every oracle call returns `OracleError::NotBuilt`. With it set, the listed game
//! sources are compiled with `cc` against our own shim headers (`shim/`) and the `tmds_oracle_game` cfg is set.
//! The game's Lua (`src/vendor/lua`) is built as a second library, see [`build_lua`].

use std::env;
use std::path::{Path, PathBuf};

/// Game sources compiled for the host, relative to `$TMDS_DECOMP_DIR/src`.
const GAME_SOURCES: &[&str] = &["io/packed_file_index.cpp"];

/// Game headers those sources include (tracked so edits in the checkout trigger a rebuild).
const GAME_HEADERS: &[&str] = &["io/file_system.h", "core/mutex.h", "core/thread.h"];

/// Directories of the decompilation searched for `"..."` includes, relative to `$TMDS_DECOMP_DIR/src`.
/// Deliberately not the decompilation's SDK or MSL include directories: those are replaced by `shim/` and the
/// host's own C/C++ library.
const GAME_INCLUDE_DIRS: &[&str] = &["io", "core"];

/// Our glue, compiled together with the game sources.
const GLUE_SOURCES: &[&str] = &[
    "cpp/vfs_index_harness.cpp",
    "cpp/normalize_path_harness.cpp",
];

/// Game functions with internal linkage (`static inline`) that no other translation unit can call. Each is cut
/// verbatim, at build time, out of its game source into `$OUT_DIR/<include>`, which a glue file includes. Nothing
/// is copied into this repository. `(game source, line the definition starts with, include file name)`.
const GAME_EXTRACTS: &[(&str, &str, &str)] = &[(
    "io/file_system.cpp",
    "static inline void normalizePath(char* path) {",
    "game_normalize_path.inc",
)];

/// The game's Lua, relative to `$TMDS_DECOMP_DIR/src`.
const LUA_DIR: &str = "vendor/lua";

/// The Lua sources in the ROM, relative to `LUA_DIR` (`docs/2026-11-22_lua_game_changes.md`, table "State": every
/// object of `liblua.a` except `lparser`, `lcode`, `ldblib`, `ldump`, `loadlib`, `lstrlib`, which are not in the
/// ROM; `liolib.c` is not even in the game's build, `Makefile`). `llex.c` is in: the game keeps its empty
/// `luaX_init`. `tm_number.c` is the game's own number conversion.
const LUA_ROM_SOURCES: &[&str] = &[
    "src/lapi.c",
    "src/ldebug.c",
    "src/ldo.c",
    "src/lfunc.c",
    "src/lgc.c",
    "src/llex.c",
    "src/lmem.c",
    "src/lobject.c",
    "src/lopcodes.c",
    "src/lstate.c",
    "src/lstring.c",
    "src/ltable.c",
    "src/ltm.c",
    "src/lundump.c",
    "src/lvm.c",
    "src/lzio.c",
    "src/tm_number.c",
    "src/lib/lauxlib.c",
    "src/lib/lbaselib.c",
    "src/lib/lmathlib.c",
    "src/lib/ltablib.c",
];

/// Compiled for linking only, never called: `lapi.c`'s `lua_dump` refers to `luaU_dump`. The game's linker drops
/// both (neither is in the ROM); a host linker still wants the reference resolved, so the stock `ldump.c` from
/// the same tree is linked rather than a stub of ours.
const LUA_LINK_ONLY_SOURCES: &[&str] = &["src/ldump.c"];

/// Directories (relative to `LUA_DIR`) whose `.h` files are mirrored, and searched for includes in this order
/// (the game's build passes `-i . -i include -i src`).
const LUA_HEADER_DIRS: &[&str] = &["include", "src"];

/// The game's build passes this as `-prefix` (forced include) to every Lua file (`Makefile`, `CFLAGS`).
const LUA_PREFIX: &str = "tm_prefix.h";

/// Host transformations of the game's Lua files, applied to the mirrored copies in `OUT_DIR` only. Each is
/// `(file relative to LUA_DIR, exact text, replacement, why)`; the text must occur exactly once (else the build
/// stops), and a replacement never changes the number of lines, so `#line` keeps every line number right.
const LUA_TRANSFORMS: &[(&str, &str, &str, &str)] = &[
    (
        "tm_prefix.h",
        "#include \"ansi_prefix.ARM.h\"",
        "/* tmds-oracle: MSL's ansi_prefix.ARM.h dropped: the host C library replaces MSL */",
        "MSL header",
    ),
    (
        "tm_prefix.h",
        "FILE *fopen(const char *, const char *);\nFILE *freopen(const char *, const char *, FILE *);\nFILE *tmpfile(void);\nint fclose(FILE *);",
        "/* tmds-oracle: */\n/* the four FILE declarations MSL's tiny I/O headers lack are dropped: */\n/* the host's <stdio.h> declares them */\n/* (redeclaring them clashes with MSVC's dllimport declarations) */",
        "MSL gap filler",
    ),
    (
        "src/llimits.h",
        "typedef unsigned long Instruction;",
        "typedef unsigned int Instruction;  /* tmds-oracle: 32 bits on every host, as the DS's unsigned long */",
        "LP64 hosts have a 64-bit long; chunks hold 4-byte instructions (header byte 8, LoadCode)",
    ),
    (
        "src/lundump.c",
        "static size_t LoadSize (LoadState* S)\n{\n size_t x;",
        "static size_t LoadSize (LoadState* S)\n{\n unsigned int x;  /* tmds-oracle: the DS's size_t is 4 bytes */",
        "64-bit hosts have an 8-byte size_t; chunks hold 4-byte sizes (header byte 7, LoadString)",
    ),
    (
        "src/lundump.c",
        " TESTSIZE(sizeof(size_t), \"size_t\");",
        " TESTSIZE(4, \"size_t\");  /* tmds-oracle: the DS's sizeof(size_t) */",
        "the header check of the size_t width must expect the DS's 4, as LoadSize now reads 4 bytes",
    ),
];

/// Our C for the Lua oracle: the run/walk glue, the game's allocator entry points (bounded), NitroSDK FX shims.
const LUA_GLUE_SOURCES: &[&str] = &["cpp/lua_harness.c", "cpp/lua_alloc.c", "cpp/nitro_fx.c"];

/// NitroSystem g3d as the game ships it, relative to `$TMDS_DECOMP_DIR/src`.
const G3D_DIR: &str = "vendor/nns_g3d";

/// The NitroSDK headers of the decompilation, relative to `$TMDS_DECOMP_DIR/src`. Searched **last**, after our
/// shims, and with `SDK_FROM_TOOL` defined (the SDK's own switch for host tools): g3d gets the SDK's G3/FX
/// constants, macros and types from them, while every SDK header that would pull in hardware code is shadowed by
/// a shim in `shim/g3d/` (see docs/oracle.md, "g3d").
const SDK_INCLUDE_DIR: &str = "vendor/NitroSDK/include";

/// g3d sources compiled whole, relative to `G3D_DIR`. `res_struct_accessor.c`: dictionaries and block lookup;
/// `kernel.c`: texture/palette binding; `model.c`: material accessors; `cgtool.c` + `cgtool/*.c`: the joint
/// scale/matrix tables NODEDESC uses and the texture-matrix functions (`cgtool.c` refers to all four tools'
/// texture functions; TM disables Si3d there, so `si3d.c` is not needed).
const G3D_SOURCES: &[&str] = &[
    "src/binres/res_struct_accessor.c",
    "src/kernel.c",
    "src/model.c",
    "src/cgtool.c",
    "src/cgtool/basic.c",
    "src/cgtool/maya.c",
    "src/cgtool/3dsmax.c",
    "src/cgtool/xsi.c",
];

/// Definitions cut verbatim out of g3d sources that cannot be compiled whole (`sbc_tm.c` is the game's whole SBC
/// interpreter and needs the geometry engine, the global state and the matrix library). Each is
/// `(file relative to G3D_DIR, return type, function name, include file name)`, located by identifiers only (see
/// [`extract_named_definition`]): exactly one definition of that name whose return type is alone on the line
/// before; the cut runs from that line to the brace that balances the definition's first `{`.
const G3D_EXTRACTS: &[(&str, &str, &str, &str)] = &[
    (
        "src/sbc_tm.c",
        "static void",
        "getRotDataByNodeData_",
        "g3d_get_rot_data.inc",
    ),
    (
        "src/sbc_tm.c",
        "void",
        "NNSi_G3dFuncSbc_NODEDESC",
        "g3d_sbc_nodedesc.inc",
    ),
];

/// Host transformations of g3d sources, applied to their mirrored copies in `$OUT_DIR/g3d/` only. Each names a
/// parameter a definition leaves unnamed (the function never reads it): mwcc accepts that in C, MSVC's C does not
/// in any mode (error C2055), GCC/Clang only as C23. `(file relative to G3D_DIR, function name, the parameter's
/// type tokens)`, located by identifiers and type tokens only (see [`name_unnamed_parameter`]): exactly one
/// definition of the function, exactly one parameter consisting of just those tokens; ` tmds_unused` is inserted
/// after the type, on the same line, so the line count is kept.
const G3D_UNNAMED_PARAMETERS: &[(&str, &str, &str)] = &[
    ("src/kernel.c", "NNS_G3dRenderObjSetCallBack", "u8*"),
    (
        "src/cgtool/basic.c",
        "NNSi_G3dGetJointScaleBasic",
        "const u8*",
    ),
    (
        "src/cgtool/maya.c",
        "texmtxCalc_flagTRS_",
        "const NNSG3dMatAnmResult*",
    ),
    (
        "src/cgtool/3dsmax.c",
        "texmtxCalc_flagTRS_",
        "const NNSG3dMatAnmResult*",
    ),
    (
        "src/cgtool/xsi.c",
        "texmtxCalc_flagTRS_",
        "const NNSG3dMatAnmResult*",
    ),
];

/// Our C for the g3d oracle: the glue the Rust side calls, and the SDK/NitroSystem stand-ins g3d links against.
const G3D_GLUE_SOURCES: &[&str] = &["cpp/g3d_harness.c", "cpp/g3d_shim.c"];

/// M3 (track pieces, collision meshes, texts): game files compiled whole, relative to `$TMDS_DECOMP_DIR/src`. The
/// game's `NameId`/`NameTable` (what a material's and a material property's name become) and the string pool they
/// keep names in: both self-contained.
const M3_GAME_SOURCES: &[&str] = &[
    "resources/name_tables.cpp",
    "resources/pooled_string_pool.cpp",
];

/// Directories (relative to `$TMDS_DECOMP_DIR/src`) searched for the game headers the M3 glue includes:
/// `file_stream.h` (io), `name_table.h` (resources), `collision_mesh.h`, `collision_grid.h`, `fx_vec3.h`,
/// `fx_vec3_impl.h` (collision), `ov002_track_piece_shape.h`, `ov002_track_piece_catalog.h` (overlay2),
/// `text_table.h` (menus).
const M3_INCLUDE_DIRS: &[&str] = &["io", "resources", "collision", "overlay2", "menus"];

/// Our glue for M3 (see docs/oracle.md, "M3").
const M3_GLUE_SOURCES: &[&str] = &[
    "cpp/m3_fs.cpp",
    "cpp/pieces_harness.cpp",
    "cpp/hzc_harness.cpp",
    "cpp/strings_harness.cpp",
];

/// How a piece of game source is found for an M3 extract (see [`extract_item`]).
enum Cut {
    /// The one item whose first line starts (after indentation) with this text.
    One(&'static str),
    /// Every line that starts with this text, as single-line items, exactly this many.
    EveryLine(&'static str, usize),
    /// The one preprocessor macro whose first line starts with this text, with its continuation lines.
    Macro(&'static str),
    /// The one definition of the C function of this name (see [`definitions`]), from the start of its line.
    Function(&'static str),
    /// The one `typedef struct/union/enum { .. } name;` of this name. `field`, a type and a member's name: only one that has
    /// this member at the start of a line (the SDK has versions for tools beside the DS's).
    Typedef {
        name: &'static str,
        field: Option<(&'static str, &'static str)>,
    },
    /// The whole file (mirrored because a host transformation applies to it).
    Whole,
}

/// A host transformation of an extract. Located by identifiers and type names only, never by a quoted statement; each
/// must apply to exactly one of the extract's items, as often as it says, and keeps the line count (see
/// [`Edit::apply`]).
enum Edit {
    /// In the one parenthesised list after `name` (a parameter list or a call's arguments), the token `from`, exactly
    /// `count` times.
    InList {
        name: &'static str,
        from: &'static str,
        to: &'static str,
        count: usize,
    },
    /// In the one parameter list of `function` (not of its destructor): the type token right before `parameter`.
    Parameter {
        function: &'static str,
        parameter: &'static str,
        from: &'static str,
        to: &'static str,
    },
    /// The casts `(from)` right before the token `before`, exactly `count` of them.
    Cast {
        before: &'static str,
        from: &'static str,
        to: &'static str,
        count: usize,
    },
    /// In the one statement that declares the local `name` with the type token `from`: every such token.
    Local {
        name: &'static str,
        from: &'static str,
        to: &'static str,
    },
    /// The one variable-length array of `char` called `name`: a `std::vector`'s storage instead.
    VariableLengthArray { name: &'static str },
    /// In the body of the one definition of `function`: `object->member[i]..[k]`, exactly `count` times, becomes
    /// `with(object, i, .., k)`. `index`: only where the first index is this.
    Indexing {
        function: &'static str,
        member: &'static str,
        index: Option<&'static str>,
        with: &'static str,
        count: usize,
    },
    /// A member of ours, first in `struct name`.
    AddMember {
        name: &'static str,
        member: &'static str,
    },
    /// The token `from`, exactly `count` times.
    Token {
        from: &'static str,
        to: &'static str,
        count: usize,
    },
    /// The one forward declaration `struct name;` (with the `template` line before it) dropped.
    DropForward { name: &'static str },
    /// The cast `(from)` right after `member =`, exactly once.
    AssignedCast {
        member: &'static str,
        from: &'static str,
        to: &'static str,
    },
}

/// One `$OUT_DIR/m3/<include>`: items cut verbatim out of one game source, in the order given, each behind a `#line`
/// pointing back at the game's file, and host transformations, `(edit, why)`, applied to the cut text only.
struct M3Extract {
    include: &'static str,
    file: &'static str,
    cuts: Vec<Cut>,
    edits: Vec<(Edit, &'static str)>,
}

/// Why both extracts of `CollisionMesh::load` need [`Edit::VariableLengthArray`].
const NO_VLA: &str = "the game turns on mwcc's C99 mode for this function's variable-length array; host C++ (MSVC) has none";

fn m3_extracts() -> Vec<M3Extract> {
    use Cut::{EveryLine, One};
    let catalog = "overlay2/ov002_track_piece_catalog.cpp";
    let piece = "overlay2/ov002_track_piece.cpp";
    let mesh = "collision/collision_mesh.cpp";
    let text = "menus/text_table.cpp";
    // The shape structs' first lines, leaked once: the build script runs once.
    let shapes: Vec<Cut> = (0..58)
        .map(|n| {
            let s: &'static str = Box::leak(
                format!("struct TrackPieceShape{n} : TrackPieceShape {{").into_boxed_str(),
            );
            One(s)
        })
        .collect();
    let offsets: Vec<Cut> = (0..14)
        .map(|n| {
            let s: &'static str =
                Box::leak(format!("static FxVec3 s_off_{n:02}[4] = {{").into_boxed_str());
            One(s)
        })
        .collect();
    let sdk = |include, file, cuts| M3Extract {
        include,
        file,
        cuts,
        edits: Vec::new(),
    };
    vec![
        // ---- NitroSDK, for shim/game ----
        sdk(
            "m3_fx.inc",
            "vendor/NitroSDK/include/nitro/fx/fx.h",
            vec![
                Cut::Typedef {
                    name: "VecFx32",
                    field: None,
                },
                Cut::Typedef {
                    name: "MtxFx43",
                    field: Some(("fx32", "m")),
                },
                One("SDK_INLINE fx32 FX32_CAST("),
                One("SDK_INLINE fx32 FX_MulInline("),
            ],
        ),
        sdk(
            "m3_fx_vec.inc",
            "vendor/NitroSDK/include/nitro/fx/fx_vec.h",
            vec![
                One("void    VEC_CrossProduct("),
                One("void    VEC_Normalize("),
            ],
        ),
        M3Extract {
            include: "m3_shape_grids.inc",
            file: catalog,
            cuts: vec![EveryLine("static const u8 s_grid_", 58)],
            edits: Vec::new(),
        },
        M3Extract {
            include: "m3_shapes.inc",
            file: catalog,
            cuts: shapes,
            edits: Vec::new(),
        },
        M3Extract {
            include: "m3_catalog.inc",
            file: catalog,
            cuts: vec![
                One("static u8 rotatedShapeGrid[0xFC];"),
                One("extern \"C\" u8* rotateShapeGrid(int rot, TrackPieceShape* shape) {"),
                One("TrackPieceCatalog* trackPieceCatalog;"),
                One("TrackPieceCatalog::TrackPieceCatalog() {"),
                One("TrackPieceShape* TrackPieceCatalog::getShape(s32 shapeId) {"),
            ],
            edits: Vec::new(),
        },
        M3Extract {
            include: "m3_model_offsets.inc",
            file: piece,
            cuts: offsets,
            edits: Vec::new(),
        },
        M3Extract {
            include: "m3_piece_code.inc",
            file: piece,
            cuts: vec![
                One("extern \"C\" void trackPieceUpdateTransform(TrackPiece* piece) {"),
                One("extern \"C\" BOOL trackPieceIsStart(TrackPiece* self) {"),
                One("extern \"C\" BOOL trackPieceIsFinish(TrackPiece* self) {"),
                One("extern \"C\" BOOL trackPieceIsMultilap(TrackPiece* self) {"),
                One("extern \"C\" BOOL trackPieceIsCheckpoint(TrackPiece* self) {"),
            ],
            edits: Vec::new(),
        },
        M3Extract {
            include: "m3_collision_mesh.inc",
            file: mesh,
            cuts: vec![
                One("CollisionMesh::CollisionMesh()"),
                One("CollisionMesh::~CollisionMesh() {"),
                One("BOOL CollisionMesh::load(const char* name_) {"),
                One("BOOL CollisionMesh::loadMaterials(const u16* hdr, FileStream* file) {"),
                One("int MaterialProperties::findFloat("),
                One("static u32 propertyCount(const MaterialFloats& properties)"),
                One("static void resizeProperties(MaterialFloats& properties, u32 count)"),
                One("static MaterialProperty<fx32>* propertyAt(MaterialFloats& properties, u32 i)"),
                One("int MaterialProperties::findBool("),
                One("static u32 propertyCount(const MaterialBools& properties)"),
                One("static void resizeProperties(MaterialBools& properties, u32 count)"),
                One("static MaterialProperty<u8>* propertyAt(MaterialBools& properties, u32 i)"),
                One("int MaterialProperties::findString("),
                One("static u32 propertyCount(const MaterialStrings& properties)"),
                One("static void resizeProperties(MaterialStrings& properties, u32 count)"),
                One(
                    "static MaterialProperty<std::string>* propertyAt(MaterialStrings& properties, u32 i)",
                ),
                One("static void assignString(std::string& s, const char* p)"),
                One("static inline void copyChars(std::string& dst, const char* src, u32 count)"),
                One(
                    "void CollisionMesh::parseMaterialValues(MaterialProperties* properties, const char* str) {",
                ),
                One("void CollisionMesh::freeFileData() {}"),
                One("void CollisionMesh::onLoaded() {}"),
                One("void CollisionMesh::onLastUser() {}"),
                One("void CollisionMesh::onFirstUser() {}"),
            ],
            edits: vec![(Edit::VariableLengthArray { name: "buf" }, NO_VLA)],
        },
        M3Extract {
            include: "m3_text_table.inc",
            file: text,
            cuts: vec![
                One("const char* stringsFolder[1] ="),
                One("const char* stringPartFolders[3] ="),
                One("const char* languageCodes[6] ="),
                One("TextTable::TextTable() {"),
                One("void TextTable::loadTokens(int region_) {"),
            ],
            edits: vec![(
                Edit::InList {
                    name: "memset",
                    from: "4",
                    to: "sizeof(char*)",
                    count: 1,
                },
                "the game clears its char* array with the DS's pointer size, which covers only half of it with 8-byte host \
                 pointers",
            )],
        },
        M3Extract {
            include: "m3_text_table_c.inc",
            file: text,
            cuts: vec![
                One("void textTableLoad(TextTable* self, int part) {"),
                One("void textTableUnload(TextTable* self) {"),
                One("void textTableSetLanguage(TextTable* self, int language) {"),
                One("void textTableReadPart(TextTable* self, const char* path, int part) {"),
                One("static inline u32 textNameHash(const char* name) {"),
                One(
                    "static inline BOOL textNameEquals(const char* candidate, const char* name, int* len) {",
                ),
                One("int textTableFindId(TextTable* self, const char* name) {"),
                One("const char* textTableGetText(TextTable* self, int id) {"),
            ],
            edits: Vec::new(),
        },
    ]
}

/// Directories (relative to `$TMDS_DECOMP_DIR/src`) searched for the headers the M4 glue and the game code it includes
/// name, after our shims. `""` is `src` itself (`vendor/lua/include/lua.h`, `lua/lua_ref.cpp`, `menus/...`).
const M4_INCLUDE_DIRS: &[&str] = &[
    "lua",
    "core",
    "io",
    "resources",
    "collision",
    "overlay2",
    "race",
    "graphics",
    "",
];

/// Our glue for M4 (see docs/oracle.md, "M4"): the track oracle, and the SDK and matrix maths it runs on.
const M4_GLUE_SOURCES: &[&str] = &[
    "cpp/tracks_harness.cpp",
    "cpp/tracks_math.cpp",
    "cpp/tracks_clip.cpp",
];

/// Game files the M4 glue `#include`s whole from the checkout (tracked so that edits trigger a rebuild).
const M4_WHOLE_FILES: &[&str] = &[
    "lua/lua_ref.cpp",
    "lua/lua_script.cpp",
    "overlay2/ov002_track_piece_catalog.cpp",
    "overlay2/ov002_track_piece_catalog.h",
    "overlay2/ov002_track_piece_info.h",
    "overlay2/ov002_track_piece_shape.h",
    "overlay2/ov002_track_piece.h",
    "overlay2/ov002_race_track.h",
    "overlay2/ov002_track_scene.h",
    "overlay2/ov002_editor_grid.h",
    "race/race_setup.h",
    "core/ref_counted.h",
    "graphics/visual.h",
    "graphics/visual3d.h",
    "collision/collision_shape.h",
    "collision/collision_shape.cpp",
    "collision/collision_mesh.h",
    "collision/collision_grid.h",
    "collision/collision_grid.cpp",
    "collision/fx_vec3.h",
    "collision/fx_vec3_impl.h",
];

/// What the M4 glue takes out of the checkout (docs/oracle.md, "M4"): the files a host transformation applies to, and
/// the definitions of files that cannot be compiled whole.
fn m4_extracts() -> Vec<M3Extract> {
    const GLOBAL_NAME: &str = "the glue includes this header inside a namespace; the type is another header's, at global \
                               scope, and this would declare a second one";
    use Cut::{EveryLine, One, Whole};
    let race_track = "overlay2/ov002_race_track.cpp";
    let mesh = "collision/collision_mesh.cpp";
    let extract = |include, file, cuts| M3Extract {
        include,
        file,
        cuts,
        edits: Vec::new(),
    };
    vec![
        // ---- Lua ----
        M3Extract {
            include: "m4_lua_ref_h.inc",
            file: "lua/lua_ref.h",
            cuts: vec![Whole],
            edits: vec![
                (
                    Edit::AddMember {
                        name: "LuaRef",
                        member: "LuaRef(const LuaRef& rhs);",
                    },
                    "LuaRef has a destructor but no copy constructor: mwcc always elides the copy of a returned local, \
                     host compilers need not, and a plain copy would share (and free) one registry reference",
                ),
                (Edit::DropForward { name: "lua_State" }, GLOBAL_NAME),
            ],
        },
        M3Extract {
            include: "m4_lua_script_h.inc",
            file: "lua/lua_script.h",
            cuts: vec![Whole],
            edits: vec![(Edit::DropForward { name: "lua_State" }, GLOBAL_NAME)],
        },
        M3Extract {
            include: "m4_script_loader_h.inc",
            file: "lua/script_loader.h",
            cuts: vec![Whole],
            edits: vec![(
                Edit::AddMember {
                    name: "LuaScriptPtr",
                    member: "LuaScriptPtr(const LuaScriptPtr& o) : ptr(o.ptr) { if (ptr != 0) { ptr->refCount++; } }",
                },
                "as LuaRef: a returned counted pointer without a copy constructor relies on mwcc's copy elision",
            )],
        },
        extract(
            "m4_script_file.inc",
            "resources/script_file.cpp",
            vec![
                EveryLine("#define LUA_SIGNATURE", 1),
                One("BOOL ScriptFile::load(const char* name_) {"),
            ],
        ),
        extract(
            "m4_reserve_names.inc",
            "core/application.cpp",
            vec![
                One("NameTable<SpriteNames>::reserve("),
                One("NameTable<MapNames>::reserve("),
                One("NameTable<GeneralNames>::reserve("),
                One("NameTable<CameraNames>::reserve("),
                One("NameTable<ScriptNames>::reserve("),
                One("NameTable<LayerNames>::reserve("),
                One("NameTable<XmlNames>::reserve("),
                One("NameTable<SoundNames>::reserve("),
                One("NameTable<GraphicsNames>::reserve("),
                One("NameTable<AnimNames>::reserve("),
            ],
        ),
        // ---- the track's header, the race setup ----
        extract(
            "m4_save_tables.inc",
            "io/save_tables.h",
            vec![
                One("enum TrackEnvironment {"),
                One("struct TrackInfo {"),
                One("struct PlatformProgressionEntry {"),
                One("struct RaceProgressionEntry {"),
                One("struct PuzzleProgressionEntry {"),
                One("struct BlockShopEntry {"),
                One("struct TrackShopEntry {"),
                One("struct SkinShopEntry {"),
                One("struct Progression {"),
                One("struct SavedTracks {"),
            ],
        ),
        extract(
            "m4_track_info.inc",
            "race/track_info.cpp",
            vec![
                One("TrackInfo::TrackInfo()"),
                One("void TrackInfo::setup("),
                One("void TrackInfo::setAuthorTime(s32 authorTime_) {"),
            ],
        ),
        extract(
            "m4_parse_info.inc",
            "io/saved_tracks.cpp",
            vec![
                One("void SavedTracks::parseInfo("),
                One("u32 SavedTracks::readU32("),
            ],
        ),
        extract(
            "m4_race_setup.inc",
            "race/race_setup.cpp",
            vec![
                One("RaceSetup* raceSetup;"),
                EveryLine("static const char* s_tbl_", 6),
                One("RaceSetup::RaceSetup() {"),
                One("extern \"C\" void raceSetupReset(RaceSetup* self) {"),
                One("extern \"C\" const char* raceSetupGetEnvironmentShortName(RaceSetup* self) {"),
                One("extern \"C\" const char* raceSetupGetGroundName(RaceSetup* self) {"),
                One("extern \"C\" const char* raceSetupGetTimeOfDayName(RaceSetup* self) {"),
                One("extern \"C\" const char* raceSetupGetDifficultyName(RaceSetup* self) {"),
                One("extern \"C\" const char* raceSetupGetMedalName(RaceSetup* self, s32 medal) {"),
                One("extern \"C\" void raceSetupReadTrackInfo("),
            ],
        ),
        // ---- the loader, the pieces, the race's track, the editor's grid ----
        M3Extract {
            include: "m4_track_piece_decls_h.inc",
            file: "overlay2/ov002_track_piece_decls.h",
            cuts: vec![Whole],
            edits: vec![
                (
                    Edit::DropForward {
                        name: "GraphicsNames",
                    },
                    GLOBAL_NAME,
                ),
                (Edit::DropForward { name: "NameId" }, GLOBAL_NAME),
            ],
        },
        M3Extract {
            include: "m4_track_loader.inc",
            file: "overlay2/ov002_track_loader.cpp",
            cuts: vec![
                One("static const fx32 pieceYOffsetByEnvironment[3] ="),
                One("extern \"C\" void trackLoaderLoadTrack("),
                One("extern \"C\" u16 trackLoaderPack("),
                One("extern \"C\" void trackLoaderUnpack("),
                One("extern \"C\" void trackLoaderUnpackInfo("),
                One("extern \"C\" void trackLoaderWriteU32("),
                One("extern \"C\" u32 trackLoaderReadU32("),
            ],
            edits: vec![
                (
                    Edit::InList {
                        name: "trackLoaderLoadTrack",
                        from: "u32",
                        to: "uintptr_t",
                        count: 1,
                    },
                    "the list holds TrackPiece pointers as u32: 4 bytes on the DS, 8 on a 64-bit host",
                ),
                (
                    Edit::Local {
                        name: "piece",
                        from: "u32",
                        to: "uintptr_t",
                    },
                    "a pointer kept in a u32",
                ),
                (
                    Edit::InList {
                        name: "trackLoaderUnpack",
                        from: "u32",
                        to: "uintptr_t",
                        count: 1,
                    },
                    "the same list",
                ),
                (
                    Edit::Cast {
                        before: "piece",
                        from: "u32",
                        to: "uintptr_t",
                        count: 1,
                    },
                    "a pointer kept in a u32",
                ),
            ],
        },
        extract(
            "m4_track_loader_struct.inc",
            "overlay2/ov002_track_loader.cpp",
            vec![One("struct TrackLoader {")],
        ),
        extract(
            "m4_track_loader_decls.inc",
            "overlay2/ov002_track_loader.cpp",
            vec![
                One("void trackLoaderUnpackInfo("),
                One("void trackLoaderWriteU32("),
                One("u32 trackLoaderReadU32("),
            ],
        ),
        extract(
            "m4_track_check.inc",
            "menus/track_check_screen.cpp",
            vec![One("void TrackCheckScreen::enter(int prevState) {")],
        ),
        M3Extract {
            include: "m4_track_piece.inc",
            file: "overlay2/ov002_track_piece.cpp",
            cuts: vec![Whole],
            edits: vec![(
                Edit::InList {
                    name: "transformMeshFromOriginal",
                    from: "u32",
                    to: "uintptr_t",
                    count: 2,
                },
                "two matrix pointers passed as u32",
            )],
        },
        M3Extract {
            include: "m4_race_track.inc",
            file: race_track,
            cuts: vec![
                One("RaceTrack* raceTrack;"),
                One("static inline s32 maxFarCullCount() {"),
                One("static inline s32 roundFx32(fx32 v) {"),
                One("static inline int radiansToIndex(fx32 rad) {"),
                One("static inline fx32 fixedMul(fx32 a, fx32 b) {"),
                One("static inline TrackPiece* findStartPiece(RaceTrack* self) {"),
                One("static inline s32 indexOfPiece(RaceTrack* self, TrackPiece* piece) {"),
                One("RaceTrack::RaceTrack()"),
                One("BOOL raceTrackLoad(RaceTrack* self) {"),
                One("RaceTrack::~RaceTrack() {"),
                One("BOOL raceTrackIsPieceNear(RaceTrack* self, s32* cell, TrackPiece* piece) {"),
                One("TrackPiece* raceTrackSetCurrentPiece("),
                One("s32 raceTrackIndexOf(RaceTrack* self, TrackPiece* piece) {"),
                One("TrackPiece* raceTrackGetPieceAt(RaceTrack* self, VecFx32* pos) {"),
                One("void raceTrackSetPieces(RaceTrack* self, TrackPiece** list, BOOL fill) {"),
                One("void raceTrackFillGrid(RaceTrack* self) {"),
                One("TrackPiece* raceTrackGetStart(RaceTrack* self) {"),
                One("u32 raceTrackCountStarts(RaceTrack* self) {"),
                One("s32 raceTrackCountFinishes(RaceTrack* self) {"),
                One("void raceTrackMakeFinishLines(RaceTrack* self) {"),
                One("void raceTrackMakeCheckpoints(RaceTrack* self) {"),
                One("void raceTrackMakeFinishLine(RaceTrack* self, TrackPiece* piece) {"),
                One("s32 raceTrackFindNeighboursOfKind("),
            ],
            edits: vec![
                (
                    Edit::Local {
                        name: "list",
                        from: "u32",
                        to: "uintptr_t",
                    },
                    "the list holds TrackPiece pointers as u32",
                ),
                (
                    Edit::Indexing {
                        function: "raceTrackFindNeighboursOfKind",
                        member: "pieces",
                        index: Some("idx"),
                        with: "tmdsPieceInSlot",
                        count: 1,
                    },
                    "an empty cell (0xff) reads pieces[255], past the 127-entry array: undefined in C++",
                ),
            ],
        },
        M3Extract {
            include: "m4_editor_grid.inc",
            file: "overlay2/ov002_editor_grid.cpp",
            cuts: vec![
                One("static const s32 pillarCostByHeight[16] = {"),
                One("struct EditorUndoEntry {"),
                One("EditorGrid* editorGrid;"),
                One("EditorGrid::EditorGrid() {"),
                One("static inline void clearRedo(EditorGrid* self) {"),
                One("extern \"C\" void editorGridAddPieces("),
                One("extern \"C\" EditorUndoEntry* editorGridAddPiece("),
                One("extern \"C\" TrackPiece* editorGridPieceAt(EditorGrid* self, VecFx32* pos) {"),
                One("extern \"C\" BOOL editorGridHasSameNeighbour("),
                One("static inline fx32 fxSign(fx32 v) {"),
                One("extern \"C\" BOOL editorGridToCell("),
            ],
            edits: vec![(
                Edit::Indexing {
                    function: "editorGridAddPiece",
                    member: "grid",
                    index: None,
                    with: "tmdsEditorCell",
                    count: 3,
                },
                "the game has no check for a footprint outside the grid; the glue refuses it instead of writing there",
            )],
        },
        // ---- the editor's bar, with a puzzle's stock ----
        extract(
            "m4_editor_folder.inc",
            "overlay2/ov002_editor_ui.cpp",
            vec![One("struct EditorFolder {")],
        ),
        M3Extract {
            include: "m4_editor_bar.inc",
            file: "overlay2/ov002_editor_ui.cpp",
            cuts: vec![
                One("extern \"C\" void editorUiOnPiecePlaced(EditorUi* self, TrackPiece* piece) {"),
                One(
                    "extern \"C\" void editorUiOnPieceRemoved(EditorUi* self, TrackPiece* piece) {",
                ),
                One("extern \"C\" EditorFolder* editorUiReadFolder("),
                One("extern \"C\" void editorUiLoadLayout(EditorUi* self) {"),
            ],
            edits: Vec::new(),
        },
        // ---- the editor at work (M21) ----
        extract(
            "m4_editor_edits.inc",
            "overlay2/ov002_editor_grid.cpp",
            vec![
                One("static const s32 envCostLimits[3] ="),
                One("static inline void pushRedo(EditorGrid* self, EditorUndoEntry* entry) {"),
                One("extern \"C\" BOOL editorGridRemovePiece("),
                One("extern \"C\" u16 editorGridNewUndoGroup(EditorGrid* self) {"),
                One("extern \"C\" void editorGridClear(EditorGrid* self, BOOL forceAll) {"),
                One("extern \"C\" BOOL editorGridFits(EditorGrid* self, TrackPiece* piece) {"),
                One("extern \"C\" TrackPiece* editorGridFindOverlap("),
                One("extern \"C\" BOOL editorGridOverlapsFixed("),
                One("extern \"C\" BOOL editorGridIsFull(EditorGrid* self) {"),
                One("extern \"C\" void editorGridPushUndo("),
                One("extern \"C\" void editorGridUndo(EditorGrid* self) {"),
                One("extern \"C\" void editorGridRedo(EditorGrid* self) {"),
                One("extern \"C\" TrackPiece* editorGridFindUndoPiece("),
            ],
        ),
        extract(
            "m4_editor_hand.inc",
            "editor/track_editor.cpp",
            vec![
                One("BOOL TrackEditor::placeNewPiece(TrackPiece* piece) {"),
                One("BOOL TrackEditor::commitMove() {"),
            ],
        ),
        extract(
            "m4_editor_heights.inc",
            "editor/track_editor.cpp",
            vec![
                One("static inline TrackPieceInfo* getPiece(void* table, u32 id) {"),
                One("static inline TrackPieceShape* getShape(void* table, u32 id) {"),
                One("static inline BOOL hasCombo(void* table, u32 id) {"),
                One("static inline fx32 intToFx32(int a) {"),
                One("static inline fx32 trackPieceMaxHeight(TrackPiece* self) {"),
            ],
        ),
        extract(
            "m4_author_retries.inc",
            "race/track_info.cpp",
            vec![One("void TrackInfo::setAuthorRetries(")],
        ),
        extract(
            "m4_race_state.inc",
            "race/race_state.cpp",
            vec![
                One("struct TrackPieceInfoView {"),
                One("static inline TrackPieceInfoView* getPiece(void* table, u32 id) {"),
                One("static inline int RAD_TO_IDX(fx32 rad) {"),
                EveryLine("#define RotY(", 1),
                One("void RaceState::restart(BOOL toStart) {"),
                One("void RaceState::setRespawnPoint("),
            ],
        ),
        // ---- the scene ----
        extract(
            "m4_track_scene.inc",
            "overlay2/ov002_track_scene.cpp",
            vec![
                One("TrackScene* trackScene;"),
                One("static inline int radiansToSinIdx(fx32 rad) {"),
                One("static inline void rotY43(fx32 rad, MtxFx43* m) {"),
                One("static inline MtxFx43* mtxOf(Visual3d* self) {"),
                One("TrackScene::TrackScene()"),
                One("TrackScene::~TrackScene() {"),
                One("extern \"C\" void trackSceneLoad(TrackScene* self) {"),
                One("extern \"C\" void trackSceneSetLights(TrackScene* self) {"),
                One("extern \"C\" void trackSceneUpdate(TrackScene* self) {"),
                One(
                    "extern \"C\" void trackSceneUpdateSky(TrackScene* self, const VecFx32* pos) {",
                ),
                One("extern \"C\" void trackSceneCreateStadiumBackdrop(TrackScene* self) {"),
                One("extern \"C\" void trackSceneCreateDesertBackdrop(TrackScene* self) {"),
                One("extern \"C\" void trackSceneCreateRallyBackdrop(TrackScene* self) {"),
                One("extern \"C\" void trackSceneLoadConfig(TrackScene* self) {"),
                One("extern \"C\" void trackSceneSetStartPoint("),
            ],
        ),
        extract(
            "m4_fx_color.inc",
            "graphics/graphics_manager.h",
            vec![One("struct FxColor {")],
        ),
        extract(
            "m4_model_exists.inc",
            "graphics/graphics_manager.cpp",
            vec![One(
                "BOOL GraphicsManager::modelExists(const NameId<GraphicsNames>& name) {",
            )],
        ),
        extract(
            "m4_visual3d.inc",
            "graphics/visual3d.cpp",
            vec![One("Visual3d::Visual3d()"), One("Visual3d::~Visual3d() {")],
        ),
        extract(
            "m4_object_pool.inc",
            "graphics/object_pool.h",
            vec![One("void* poolAlloc("), One("void poolFree(")],
        ),
        extract(
            "m4_set_model_name.inc",
            "menus/shop_block_list_screen.h",
            vec![One("static void setModelName(")],
        ),
        extract(
            "m4_visual.inc",
            "graphics/visual.cpp",
            vec![One("Visual::Visual()")],
        ),
        extract(
            "m4_visual3d_next.inc",
            "graphics/graphics_manager.cpp",
            vec![One("RefPtr<Visual> Visual3d::getNext()")],
        ),
        extract(
            "m4_piece_model.inc",
            "editor/track_editor.cpp",
            vec![One("RefPtr<Visual3d> TrackPiece::getModel()")],
        ),
        extract(
            "m4_particle_system.inc",
            "overlay2/ov002_track_scene.cpp",
            vec![One("static inline void setParticleSys(")],
        ),
        extract(
            "m4_particle_texture.inc",
            "overlay2/ov002_spray_emitter.cpp",
            vec![One("void visualParticleSetTexture(")],
        ),
        // ---- collision ----
        M3Extract {
            include: "m4_collision_world_h.inc",
            file: "collision/collision_world.h",
            cuts: vec![Whole],
            edits: vec![(
                Edit::InList {
                    name: "transformMeshFromOriginal",
                    from: "u32",
                    to: "uintptr_t",
                    count: 2,
                },
                "two matrix pointers passed as u32",
            )],
        },
        extract(
            "m4_collision_world.inc",
            "collision/collision_world.cpp",
            vec![
                One("struct Plane3dPrimitive : PlaneShape {"),
                One("CollisionShape* CollisionWorld::createPlane("),
                One("CollisionShape* CollisionWorld::createTrimesh("),
                One("BOOL CollisionWorld::castSegment("),
                One("void CollisionWorld::addShape(CollisionShape* shape) {"),
                One("void CollisionWorld::removeShape(CollisionShape* shape) {"),
            ],
        ),
        M3Extract {
            include: "m4_collision_mesh.inc",
            file: mesh,
            cuts: vec![
                One("static BOOL collectCellTriangles(u32* cell, CollisionMesh* mesh);"),
                One("CollisionMesh::CollisionMesh()"),
                One("CollisionMesh::~CollisionMesh() {"),
                One("void CollisionMesh::queryTrianglesAlongSegment("),
                One("void CollisionMesh::func_0206b108() {}"),
                One("BOOL CollisionMesh::load(const char* name_) {"),
                One("void CollisionMesh::transform("),
                One("void CollisionMesh::transformFromOriginal("),
                One("void CollisionMesh::recomputeNormals() {"),
                One("BOOL CollisionMesh::loadMaterials(const u16* hdr, FileStream* file) {"),
                One("static BOOL collectCellTriangles(u32* cell, CollisionMesh* mesh) {"),
                One("void CollisionMesh::computeNormals() {"),
                One("void CollisionMesh::freeFileData() {}"),
                One("void CollisionMesh::onLoaded() {}"),
                One("void CollisionMesh::onLastUser() {}"),
                One("void CollisionMesh::onFirstUser() {}"),
            ],
            edits: vec![(Edit::VariableLengthArray { name: "buf" }, NO_VLA)],
        },
        extract(
            "m4_build_grid.inc",
            mesh,
            vec![
                One("static u32 gridInsertTriangle;"),
                One("static BOOL addTriangleToCell(u32* cell, CollisionMesh* mesh);"),
                One("void CollisionMesh::buildGrid(const u32* dims) {"),
                One("static BOOL addTriangleToCell(u32* cell, CollisionMesh* mesh) {"),
                One("void CollisionMesh::createGrid(u32 x, u32 y, u32 z) {"),
            ],
        ),
        extract(
            "m4_unit_cube.inc",
            "collision/collision_tests.cpp",
            vec![
                One("struct CollidePlane {"),
                One("struct CollideTriangle {"),
                One("struct ClipPolygon {"),
                One("extern \"C\" BOOL clipPolygonToPlane("),
                One("static FxVec3 cubeAxisX("),
                One("static FxVec3 cubeAxisY("),
                One("static FxVec3 cubeAxisZ("),
                One("extern \"C\" BOOL triangleOverlapsUnitCube("),
            ],
        ),
        extract(
            "m4_clip_polygon.inc",
            "collision/collision_geometry.cpp",
            vec![
                One("struct ClipPolygon {"),
                One("struct ClipPlane {"),
                One("static inline fx32 dotFx("),
                One("extern \"C\" BOOL clipPolygonToPlane("),
            ],
        ),
        M3Extract {
            include: "m4_trimesh.inc",
            file: "collision/trimesh_primitive.cpp",
            cuts: vec![
                One("extern \"C\" BOOL intersectSegmentTriangle("),
                One("struct TriangleIndexList : std::vector<u32> {};"),
                One("extern \"C\" TriangleIndexList candidateTriangles;"),
                One("TriangleIndexList candidateTriangles;"),
                One("static inline CollisionMesh* trimeshMesh(TrimeshPrimitive* self) {"),
                One("TrimeshPrimitive::TrimeshPrimitive("),
                One("TrimeshPrimitive::~TrimeshPrimitive() {}"),
                One("BOOL TrimeshPrimitive::intersectSegment("),
                One("void TrimeshPrimitive::transformMeshFromOriginal("),
                One("BOOL intersectSegmentTriangle("),
            ],
            edits: vec![(
                Edit::InList {
                    name: "transformMeshFromOriginal",
                    from: "u32",
                    to: "uintptr_t",
                    count: 2,
                },
                "two matrix pointers passed as u32",
            )],
        },
        extract(
            "m4_matrix_math.inc",
            "collision/matrix_math.cpp",
            vec![
                One("static inline void crossProduct("),
                One("struct RowMtx43 {"),
                One("extern \"C\" void mtxBasisFromDirection("),
            ],
        ),
        // ---- medals and times ----
        extract(
            "m4_progression_decls.inc",
            "io/progression.cpp",
            vec![
                One("void loadPlatformProgression(Progression* self);"),
                One("void loadRaceProgression(Progression* self);"),
                One("void loadPuzzleProgression(Progression* self);"),
            ],
        ),
        extract(
            "m4_progression.inc",
            "io/progression.cpp",
            vec![
                One("static const char* difficultyNames[] ="),
                One("Progression* progression;"),
                One("static inline int difficultyIndex(const char* name) {"),
                One("Progression::Progression() {"),
                One("void getRequiredMedals("),
                One("void getPlatformMedalTargets("),
                One("void getPuzzleMedalTargets("),
                One("void loadPlatformProgression(Progression* self) {"),
                One("void loadRaceProgression(Progression* self) {"),
                One("void loadPuzzleProgression(Progression* self) {"),
            ],
        ),
        extract(
            "m4_car_recording.inc",
            "race/car_recording.cpp",
            vec![One("void CarRecording::loadFile(const char* path) {")],
        ),
        extract(
            "m4_race_medal.inc",
            "menus/race_result_screens.cpp",
            vec![
                One("s32 RaceResultScreen::getRaceMedal() {"),
                One("s32 RaceResultScreen::getPlatformMedal() {"),
            ],
        ),
        extract(
            "m4_hud_timer.inc",
            "overlay2/ov002_hud_timer.cpp",
            vec![One("void HudTimer::updateDigits() {")],
        ),
        // ---- NitroSDK fixed point (the ROM's library; asm functions and the divider are ours, cpp/tracks_math.cpp) ----
        extract(
            "m4_fx_inline.inc",
            "vendor/NitroSDK/include/nitro/fx/fx.h",
            vec![
                One("SDK_INLINE fx32 FX_Floor(fx32 v)"),
                One("SDK_INLINE fx32 FX32_CAST(s64 res)"),
                One("SDK_INLINE fx32 FX_MulInline(fx32 v1, fx32 v2)"),
            ],
        ),
        extract(
            "m4_fx_trig.inc",
            "vendor/NitroSDK/include/nitro/fx/fx_trig.h",
            vec![
                One("SDK_INLINE fx16 FX_SinIdx(int idx)"),
                One("SDK_INLINE fx16 FX_CosIdx(int idx)"),
            ],
        ),
        extract(
            "m4_vec_set.inc",
            "vendor/NitroSDK/include/nitro/fx/fx_vec.h",
            vec![One(
                "SDK_INLINE void VEC_Set(VecFx32 *a, fx32 x, fx32 y, fx32 z)",
            )],
        ),
        extract(
            "m4_fx_decls.inc",
            "vendor/NitroSDK/include/nitro/fx/fx_cp.h",
            vec![
                One("fx32    FX_Div("),
                One("fx64c   FX_DivFx64c("),
                One("fx32    FX_Sqrt("),
                One("fx32    FX_Inv("),
                One("fx64c   FX_InvFx64c("),
                One("s32     FX_ModS32("),
            ],
        ),
        extract(
            "m4_vec_decls.inc",
            "vendor/NitroSDK/include/nitro/fx/fx_vec.h",
            vec![
                One("void    VEC_CrossProduct("),
                One("fx32    VEC_Mag("),
                One("void    VEC_Normalize("),
            ],
        ),
        extract(
            "m4_mtx33_decls.inc",
            "vendor/NitroSDK/include/nitro/fx/fx_mtx33.h",
            vec![One("void    MTX_RotAxis33("), One("void    MTX_MultVec33(")],
        ),
        extract(
            "m4_mtx43_decls.inc",
            "vendor/NitroSDK/include/nitro/fx/fx_mtx43.h",
            vec![
                One("void    MTX_RotAxis43("),
                One("int     MTX_Inverse43("),
                One("void    MTX_MultVec43("),
            ],
        ),
        extract(
            "m4_fx_cp.inc",
            "vendor/NitroSDK/src/fx/src/fx_cp.c",
            vec![
                EveryLine("#define FX_DIV_SHIFT", 1),
                EveryLine("#define FX_DIV_1_2", 1),
                EveryLine("#define FX_SQRT_SHIFT", 1),
                EveryLine("#define FX_SQRT_1_2", 1),
                One("void FX_DivAsync(fx32 numer, fx32 denom)"),
                One("void FX_InvAsync(fx32 denom)"),
                One("fx32 FX_GetDivResult(void)"),
                One("fx32 FX_GetSqrtResult(void)"),
                One("fx32 FX_Div(fx32 numer, fx32 denom)"),
                One("fx64c FX_DivFx64c(fx32 numer, fx32 denom)"),
                One("fx32 FX_Inv(fx32 denom)"),
                One("fx64c FX_InvFx64c(fx32 denom)"),
                One("fx32 FX_Sqrt(fx32 x)"),
                One("s32 FX_ModS32(s32 a, s32 b)"),
            ],
        ),
        extract(
            "m4_fx_vec.inc",
            "vendor/NitroSDK/src/fx/src/fx_vec.c",
            vec![
                One("void VEC_CrossProduct("),
                One("fx32 VEC_Mag("),
                One("void VEC_Normalize("),
            ],
        ),
        extract(
            "m4_fx_mtx33.inc",
            "vendor/NitroSDK/src/fx/src/fx_mtx33.c",
            vec![
                One("inline fx32 mul64("),
                One("void MTX_RotAxis33("),
                One("void MTX_MultVec33("),
            ],
        ),
        extract(
            "m4_fx_mtx43.inc",
            "vendor/NitroSDK/src/fx/src/fx_mtx43.c",
            vec![
                One("void MTX_RotAxis43("),
                One("int MTX_Inverse43("),
                One("void MTX_MultVec43("),
            ],
        ),
    ]
}

/// Directories (relative to `$TMDS_DECOMP_DIR/src`) searched for the headers the M5 glue and the game code it includes
/// name, after our shims.
const M5_INCLUDE_DIRS: &[&str] = &[
    "lua",
    "core",
    "io",
    "resources",
    "collision",
    "car",
    "overlay2",
    "race",
    "graphics",
    "",
];

/// Our glue for M5 (see docs/oracle.md, "M5"), one file per set of game declarations that cannot share a namespace.
const M5_GLUE_SOURCES: &[&str] = &[
    "cpp/cars_harness.cpp",
    "cpp/cars_model.cpp",
    "cpp/cars_ghost.cpp",
    "cpp/cars_math.cpp",
];

/// Game files the M5 glue `#include`s whole from the checkout (tracked so that edits trigger a rebuild).
const M5_WHOLE_FILES: &[&str] = &[
    "lua/lua_ref.cpp",
    "lua/lua_script.cpp",
    "core/random_generators.cpp",
    "core/random_generators.h",
    "core/ref_counted.h",
    "core/startup_globals.h",
    "io/file_stream.h",
    "io/save_tables.h",
    "io/shop_locks.cpp",
    "car/car_physics.cpp",
    "car/car_physics.h",
    "car/car_wheel.cpp",
    "car/car_params.h",
    "car/vehicle_config.h",
    "overlay2/ov002_gearbox.cpp",
    "overlay2/ov002_gearbox.h",
    "overlay2/ov002_local_player.h",
    "overlay2/ov002_player.h",
    "overlay2/ov002_player_car.h",
    "race/car_recording.h",
    "race/recording_manager.h",
    "race/race_setup.h",
    "graphics/visual.h",
    "graphics/visual3d.h",
    "collision/collision_shape.h",
    "collision/collision_shape.cpp",
    "collision/fx_vec3.h",
    "collision/fx_vec3_impl.h",
];

/// What the M5 glue takes out of the checkout besides whole files (docs/oracle.md, "M5"). It also uses extracts of
/// [`m4_extracts`]: the fixed-point library, `LuaRef`, `Visual`/`Visual3d`, the collision world's header.
fn m5_extracts() -> Vec<M3Extract> {
    use Cut::{EveryLine, Macro, One};
    let car = "overlay2/ov002_player_car.cpp";
    const POINTER: &str =
        "a pointer kept in a 32-bit integer: 4 bytes on the DS, 8 on a 64-bit host";
    let extract = |include, file, cuts| M3Extract {
        include,
        file,
        cuts,
        edits: Vec::new(),
    };
    let pointer = |function, parameter, from| {
        (
            Edit::Parameter {
                function,
                parameter,
                from,
                to: "intptr_t",
            },
            POINTER,
        )
    };
    vec![
        // ---- NitroSDK ----
        extract(
            "m5_math_abs.inc",
            "vendor/NitroSDK/include/nitro/math/math.h",
            vec![EveryLine("#define MATH_ABS(", 1)],
        ),
        extract(
            "m5_fx_mul64_macro.inc",
            "vendor/NitroSDK/include/nitro/code32.h",
            vec![EveryLine("#define FX_Mul32x64c(", 1)],
        ),
        extract(
            "m5_fx_mul64.inc",
            "vendor/NitroSDK/include/nitro/fx/fx.h",
            vec![One("SDK_INLINE fx32 FX_Mul32x64cInline(")],
        ),
        extract(
            "m5_mtx33_decls.inc",
            "vendor/NitroSDK/include/nitro/fx/fx_mtx33.h",
            vec![One("void    MTX_Concat33(")],
        ),
        extract(
            "m5_mtx43_decls.inc",
            "vendor/NitroSDK/include/nitro/fx/fx_mtx43.h",
            vec![One("void    MTX_Concat43(")],
        ),
        extract(
            "m5_fx_mtx33.inc",
            "vendor/NitroSDK/src/fx/src/fx_mtx33.c",
            vec![One("void MTX_Concat33(")],
        ),
        extract(
            "m5_fx_mtx43.inc",
            "vendor/NitroSDK/src/fx/src/fx_mtx43.c",
            vec![One("void MTX_Concat43(")],
        ),
        // ---- the vehicles, the race setup, the shop ----
        extract(
            "m5_frame_time.inc",
            "core/startup_globals.cpp",
            vec![
                EveryLine("fx32 frameTime = ", 1),
                EveryLine("s32 framesPerSecond = ", 1),
                EveryLine("s32 refreshRate = ", 1),
            ],
        ),
        extract(
            "m5_race_setup.inc",
            "race/race_setup.cpp",
            vec![
                One("RaceSetup* raceSetup;"),
                EveryLine("static const char* s_tbl_020e14b4[", 1),
                One("RaceSetup::RaceSetup() {"),
                One("extern \"C\" void raceSetupAddPlayer("),
                One("extern \"C\" const char* raceSetupGetEnvironmentName("),
            ],
        ),
        extract(
            "m5_vehicle_config.inc",
            "car/vehicle_config.cpp",
            vec![
                One("VehicleConfig* vehicleConfig;"),
                One("VehicleConfig::VehicleConfig()"),
                One("VehicleConfig::~VehicleConfig() {"),
                One("void VehicleConfig::loadParams() {"),
                One("const CarParams* VehicleConfig::getCarParams("),
                One("CarPhysics* VehicleConfig::createCar("),
                One("void VehicleConfig::getWheels("),
                One("BOOL VehicleConfig::getSurfaceParams("),
            ],
        ),
        extract(
            "m5_progression.inc",
            "io/progression.cpp",
            vec![
                One("static inline ShopLocks* getShopLocks() {"),
                One("Progression::Progression() {"),
            ],
        ),
        extract(
            "m5_skin_shop.inc",
            "io/progression.cpp",
            vec![
                One("SkinShopEntry* getSkinShopEntry("),
                One("u8 isSkinLocked("),
                One("void loadSkinShop(Progression* self) {"),
            ],
        ),
        // ---- the collision world (the ground plane) ----
        extract(
            "m5_collision_world.inc",
            "collision/collision_world.cpp",
            vec![
                One("struct Plane3dPrimitive : PlaneShape {"),
                One("CollisionShape* CollisionWorld::createPlane("),
                One("void CollisionWorld::setQueryMasks("),
                One("void CollisionWorld::queueSegment("),
                One("BOOL CollisionWorld::castQueuedSegments() {"),
                One("void CollisionWorld::addShape("),
            ],
        ),
        // ---- the car's visuals ----
        extract(
            "m5_car_views.inc",
            car,
            vec![
                One("struct PlayerNameText : ParticleSystem {"),
                One("struct PlayerNameBacking : ParticleSystem {"),
                One("struct VehicleConfig {"),
                One("struct CarParams {"),
                One("struct PlayerView {"),
                One("struct PlayerManager {"),
                One("static inline FxVec3& posOf("),
                One("struct SprayEmitter : virtual RefCounted {}"),
                One("struct FineSmokeEmitter : virtual RefCounted {"),
                Macro("#define UNK_OV002_0210BDDC_PTR("),
                One("struct Visual3dRef {"),
                One("struct SprayEmitterRef {"),
                One("struct FineSmokeEmitterRef {"),
                One("struct EditorGridOverlay;"),
            ],
        ),
        extract(
            "m5_car_overlay_ref.inc",
            car,
            vec![One("struct RefPtr<EditorGridOverlay> {")],
        ),
        extract(
            "m5_car_shader.inc",
            car,
            vec![
                One("struct VisualShader : virtual RefCounted {"),
                One("static inline RefPtr<VisualShader>& matOf("),
            ],
        ),
        M3Extract {
            include: "m5_car_struct.inc",
            file: car,
            cuts: vec![
                One("struct PlayerCar : RefCounted {"),
                One("struct PlayerCarView : PlayerCar {"),
            ],
            edits: vec![
                (
                    Edit::Local {
                        name: "player",
                        from: "s32",
                        to: "intptr_t",
                    },
                    POINTER,
                ),
                pointer("PlayerCar", "player_", "int"),
                pointer("PlayerCar", "name", "int"),
            ],
        },
        M3Extract {
            include: "m5_car_helpers.inc",
            file: car,
            cuts: vec![
                One("static inline BOOL isGhost("),
                One("static inline int radiansToSinIdx("),
                One("VisualShader::~VisualShader() {}"),
                One("static inline void setSys("),
                One("static inline fx32 safeDiv("),
                One("static inline void setMat("),
                One("static inline GraphicsManagerBase* gfx() {"),
                One("static inline u32 playerId("),
                One("enum CarLod {"),
            ],
            edits: vec![
                pointer("isGhost", "who", "s32"),
                (
                    Edit::Cast {
                        before: "self",
                        from: "s32",
                        to: "intptr_t",
                        count: 1,
                    },
                    POINTER,
                ),
                pointer("playerId", "player", "int"),
            ],
        },
        M3Extract {
            include: "m5_car_constructor.inc",
            file: car,
            cuts: vec![
                One("PlayerCar::PlayerCar("),
                One("PlayerCar::~PlayerCar() {"),
            ],
            edits: vec![
                pointer("PlayerCar", "player_", "int"),
                pointer("PlayerCar", "name", "int"),
                (
                    Edit::Cast {
                        before: "players",
                        from: "s32",
                        to: "intptr_t",
                        count: 2,
                    },
                    POINTER,
                ),
            ],
        },
        extract(
            "m5_car_drift.inc",
            car,
            vec![One("fx32 smokeDriftSpeed = ")],
        ),
        extract(
            "m5_car_functions.inc",
            car,
            vec![
                One("void playerCarUpdate("),
                One("void playerCarSetLod("),
                One("void playerCarPlaceWheels("),
                One("void PlayerCarView::setHubMatrix("),
                One("void PlayerCarView::setWheel("),
                One("void playerCarSetSkin("),
            ],
        ),
        // ---- the ghosts ----
        extract(
            "m5_recording.inc",
            "race/car_recording.cpp",
            vec![
                One("typedef FxVec3 V;"),
                EveryLine("#define ROW(", 1),
                One("CarRecording::CarRecording()"),
                One("CarRecording::~CarRecording() {"),
                One("void CarRecording::rewind() {"),
                One("void CarRecording::resume() {"),
                One("void CarRecording::begin("),
                One("void CarRecording::stepFrame() {"),
                One("static inline void crossProduct("),
                One("void CarRecording::readFrame() {"),
                One("void CarRecording::loadFile("),
                One("u32 CarRecording::getCheckpointTime("),
                One("void CarRecording::setCheckpointTime("),
            ],
        ),
        extract(
            "m5_row_mtx43.inc",
            "collision/matrix_math.cpp",
            vec![One("struct RowMtx43 {")],
        ),
        extract(
            "m5_recording_views.inc",
            "race/car_recording.cpp",
            vec![One("struct PlayerCarWheelsView {")],
        ),
        extract(
            "m5_recording_write.inc",
            "race/car_recording.cpp",
            vec![
                One("static inline V operator-("),
                One("static inline s32 absS32("),
                One("void CarRecording::writeFrame() {"),
            ],
        ),
        extract(
            "m5_player.inc",
            "overlay2/ov002_player.cpp",
            vec![
                One("static inline FxVec3 scaled("),
                EveryLine("#define POS(", 1),
                One("Player::Player("),
                One("void Player::placeCar("),
                One("void Player::reset() {"),
                One("void Player::placeAtStart() {"),
                One("void Player::update(int frames) {"),
            ],
        ),
        // ---- the local player and the recording manager (M6's live race) ----
        extract(
            "m5_local_player.inc",
            "overlay2/ov002_local_player.cpp",
            vec![
                One("LocalPlayer::LocalPlayer("),
                One("void LocalPlayer::start() {"),
                One("void LocalPlayer::placeAtStart() {"),
                One("void LocalPlayer::reset() {"),
            ],
        ),
        extract(
            "m5_step_recording.inc",
            "race/recording_manager.cpp",
            vec![One("void RecordingManager::stepRecording() {")],
        ),
        extract(
            "m5_ghost_player.inc",
            "overlay2/ov002_ghost_player.cpp",
            vec![
                One("struct PlayerCarView {"),
                One("static inline const MtxFx43* getMatrix("),
                One("static inline fx32 getWheelAngle("),
                One("static inline fx32 getSteering("),
                One("static inline u32 getWheelCompression("),
                One("static inline int radToIdx("),
                EveryLine("#define TRANS(", 1),
                EveryLine("#define CAR(", 1),
                One("struct GhostPlayer : Player {"),
                One("GhostPlayer::GhostPlayer("),
                One("void GhostPlayer::update(int frames) {"),
                One("void GhostPlayer::reset() {"),
                One("void GhostPlayer::start() {"),
            ],
        ),
    ]
}

/// Our glue for M6 (see docs/oracle.md, "M6"). The recordings themselves are `cpp/cars_ghost.cpp`'s (M5).
const M6_GLUE_SOURCES: &[&str] = &["cpp/ghosts_race.cpp", "cpp/ghosts_math.cpp"];

/// Game files the M6 glue `#include`s whole from the checkout (tracked so that edits trigger a rebuild).
const M6_WHOLE_FILES: &[&str] = &[
    "collision/trigger_plane.cpp",
    "collision/trigger_plane.h",
    "collision/trigger.cpp",
    "collision/trigger.h",
    "collision/checkpoint_trigger_part.cpp",
    "collision/matrix_math.h",
    "collision/fx_vec3.h",
    "collision/fx_vec3_impl.h",
    "core/ref_counted.h",
    "core/startup_globals.h",
    "core/timer.h",
    "graphics/object_pool.h",
    "overlay2/ov002_editor_grid_decls.h",
    "overlay2/ov002_track_object_setup.h",
    "overlay2/ov002_trigger_list.h",
];

/// What the M6 glue takes out of the checkout besides whole files (docs/oracle.md, "M6").
fn m6_extracts() -> Vec<M3Extract> {
    use Cut::{EveryLine, One, Whole};
    let race_track = "overlay2/ov002_race_track.cpp";
    let race_state = "race/race_state.cpp";
    let extract = |include, file, cuts| M3Extract {
        include,
        file,
        cuts,
        edits: Vec::new(),
    };
    vec![
        // ---- NitroSDK, matrices ----
        extract(
            "m6_vec_decls.inc",
            "vendor/NitroSDK/include/nitro/fx/fx_vec.h",
            vec![One("fx32    VEC_Distance(")],
        ),
        extract(
            "m6_vec.inc",
            "vendor/NitroSDK/src/fx/src/fx_vec.c",
            vec![One("fx32 VEC_Distance(")],
        ),
        extract(
            "m6_invert.inc",
            "collision/matrix_math.cpp",
            vec![
                One("struct RowMtx43 {"),
                One("extern \"C\" BOOL mtxInvert43("),
            ],
        ),
        // ---- the triggers ----
        // Whole, but as a copy: next to the file its own directory's headers would win over the stand-ins.
        extract(
            "m6_trigger_list.inc",
            "overlay2/ov002_trigger_list.cpp",
            vec![Whole],
        ),
        extract(
            "m6_finish_part.inc",
            "overlay2/ov002_editor_grid.cpp",
            vec![
                One("extern \"C\" void finishLinePartInit("),
                One("extern \"C\" void finishLinePartOnEnter("),
                One("extern \"C\" void finishLinePartOnStay("),
                One("extern \"C\" void finishLinePartOnLeave("),
                One("extern \"C\" void finishLinePartUpdate("),
                One("extern \"C\" void finishLinePartReset("),
                One("extern \"C\" void finishLinePartSetPosition("),
                One("extern \"C\" void finishLinePartSetMatrix("),
            ],
        ),
        extract(
            "m6_finish_part_struct.inc",
            race_track,
            vec![One("struct FinishLineTriggerPart {")],
        ),
        // Class templates: the glue writes the `template` line before each.
        extract(
            "m6_checkpoint_trigger.inc",
            race_track,
            vec![One("struct CheckpointTrigger_T : Trigger {")],
        ),
        extract(
            "m6_checkpoint_trigger_flag.inc",
            race_track,
            vec![One("u8 CheckpointTrigger_T<N>::s_unk;")],
        ),
        extract(
            "m6_checkpoint_trigger_debug.inc",
            race_track,
            vec![One("void CheckpointTrigger_T<0>::setDebugDrawn(")],
        ),
        extract(
            "m6_finish_trigger.inc",
            race_track,
            vec![One("struct FinishLineTrigger_T : Trigger {")],
        ),
        extract(
            "m6_finish_trigger_flag.inc",
            race_track,
            vec![One("u8 FinishLineTrigger_T<N>::s_unk;")],
        ),
        // ---- the race ----
        extract(
            "m6_track_piece.inc",
            "overlay2/ov002_track_piece.cpp",
            vec![One("extern \"C\" BOOL trackPieceIsMultilap(")],
        ),
        extract(
            "m6_race_track.inc",
            race_track,
            vec![
                One("static inline s32 indexOfPiece("),
                One("static inline s32 followedPlayerIndex("),
                One("s32 raceTrackGetFollowedPlayer("),
                One("void raceTrackOnCheckpoint("),
                One("void raceTrackOnFinishLine("),
                One("s32 raceTrackIndexOf("),
            ],
        ),
        extract(
            "m6_piece_info_view.inc",
            race_state,
            vec![One("struct TrackPieceInfoView {")],
        ),
        extract(
            "m6_race_state.inc",
            race_state,
            vec![
                One("static inline int RAD_TO_IDX(fx32 rad) {"),
                EveryLine("#define RotY(", 1),
                One("void RaceState::onFinishLine("),
                One("void RaceState::onCheckpoint("),
            ],
        ),
        extract(
            "m6_local_player.inc",
            "overlay2/ov002_local_player.cpp",
            vec![One("void localPlayerPassCheckpoint(")],
        ),
        // ---- the HUD ----
        extract(
            "m6_split_time.inc",
            "hud/split_time_display.cpp",
            vec![
                One("void SplitTimeDisplay::setShown("),
                One("void SplitTimeDisplay::setAhead() {"),
                One("void SplitTimeDisplay::setBehind() {"),
                One("void SplitTimeDisplay::setTime("),
                One("void SplitTimeDisplay::redraw() {"),
            ],
        ),
        extract(
            "m6_speedometer.inc",
            "hud/speedometer.cpp",
            vec![
                One("static const s32 speedDigitWidths[10] ="),
                One("void Speedometer::update("),
            ],
        ),
        extract(
            "m6_timer.inc",
            "core/startup_globals.cpp",
            vec![One("void Timer::advanceFrames(")],
        ),
        extract(
            "m6_race_hud.inc",
            "overlay2/ov002_race_hud.cpp",
            vec![
                One("void raceHudOnCheckpoint("),
                One("void raceHudShowSplitGhost("),
                One("void raceHudOnFinish("),
            ],
        ),
    ]
}

/// Directories (relative to `$TMDS_DECOMP_DIR/src`) searched for the headers the M7 glue and the game code it includes
/// name, after our shims.
const M7_INCLUDE_DIRS: &[&str] = &["lua", "core", "io", "resources", "collision", "sound", ""];

/// Our glue for M7 (see docs/oracle.md, "M7"): texts, pictures, sounds.
const M7_GLUE_SOURCES: &[&str] = &["cpp/ui_text.cpp", "cpp/ui_pictures.cpp", "cpp/ui_sound.cpp"];

/// Files the M7 glue `#include`s whole from the checkout (tracked so that edits trigger a rebuild).
const M7_WHOLE_FILES: &[&str] = &[
    "lua/lua_ref.cpp",
    "lua/lua_script.cpp",
    "core/ref_counted.h",
    "core/vec2.h",
    "graphics/visual_context.h",
    "menus/ui_ptr.h",
    "io/file_stream.h",
    "resources/char_area.cpp",
    "resources/char_area.h",
    "resources/palette_slots.cpp",
    "resources/palette_slots.h",
    "resources/map_screen.h",
    "resources/map_characters.h",
    "resources/map_palette.h",
    "sound/sound_types.h",
    "sound/sound_system.h",
    "sound/sound_bank_names.cpp",
    "sound/sound_effect_names.cpp",
    "sound/sound_effect_names.h",
    "vendor/NitroSDK/src/snd/common/src/snd_util.c",
    "vendor/NitroSDK/include/nitro/snd/common/util.h",
    "vendor/NitroSDK/include/nitro/snd/common/channel.h",
];

/// What the M7 glue takes out of the checkout besides whole files (docs/oracle.md, "M7").
fn m7_extracts() -> Vec<M3Extract> {
    use Cut::{EveryLine, Function, One, Typedef, Whole};
    const POINTER: &str =
        "a pointer kept in a 32-bit integer: 4 bytes on the DS, 8 on a 64-bit host";
    let nodes = "menus/ui_nodes.h";
    let factory = "menus/ui_factory.cpp";
    let tile_map = "graphics/visual2d_tile_map_context.cpp";
    let sprite = "graphics/visual2d_sprite_context_fast.cpp";
    let manager = "sound/audio_manager.cpp";
    let extract = |include, file, cuts| M3Extract {
        include,
        file,
        cuts,
        edits: Vec::new(),
    };
    let plain = |name| Typedef { name, field: None };
    let widened = |before, count| {
        (
            Edit::Cast {
                before,
                from: "u32",
                to: "uintptr_t",
                count,
            },
            POINTER,
        )
    };
    vec![
        // ---- texts ----
        extract(
            "m7_ui_nodes.inc",
            nodes,
            vec![
                One("struct Font : RefCounted {"),
                One("struct FxSize2 {"),
                One("struct NodeSprite {"),
                One("struct UiSpriteEntry {"),
                One("struct UiFactory {"),
            ],
        ),
        extract(
            "m7_font.inc",
            "menus/font.cpp",
            vec![
                EveryLine("#define INT_TO_FX(", 1),
                One("Font::Font("),
                One("extern \"C\" void layoutText("),
                One("extern \"C\" s32 getTextWidth("),
            ],
        ),
        extract(
            "m7_load_fonts.inc",
            factory,
            vec![
                One("const char* fontNames[5] ="),
                One("const char* heightKey ="),
                One("const char* spaceWidthKey ="),
                One("const char* upperCaseOnlyKey ="),
                One("const char* glyphsKey ="),
                One("const char* resourceKey ="),
                One("UiFactory::UiFactory()"),
                One("void loadFonts("),
            ],
        ),
        // ---- screens ----
        extract(
            "m7_map_screen.inc",
            "resources/map_screen.cpp",
            vec![
                One("struct NnsFileHeaderView {"),
                One("struct ScreenBlock {"),
                One("MapScreen::MapScreen()"),
                One("MapScreen::~MapScreen() {"),
                One("BOOL MapScreen::load("),
                One("RefPtr<Resource<MapNames> > MapScreenTable::create("),
                One("void MapScreen::freeFileData() {"),
                One("void MapScreen::onLoaded() {}"),
                One("void MapScreen::onLastUser() {}"),
                One("void MapScreen::onFirstUser() {}"),
            ],
        ),
        extract(
            "m7_map_characters.inc",
            "resources/map_characters.cpp",
            vec![
                One("MapCharacters::MapCharacters()"),
                One("MapCharacters::~MapCharacters() {"),
                One("BOOL MapCharacters::load("),
                One("RefPtr<Resource<MapNames> > MapCharTable::create("),
                One("void MapCharacters::freeFileData() {"),
                One("void MapCharacters::setCharSlot("),
                One("void MapCharacters::freeSlot("),
                One("void MapCharacters::onLoaded() {}"),
                One("void MapCharacters::onLastUser() {}"),
                One("void MapCharacters::onFirstUser() {}"),
            ],
        ),
        extract(
            "m7_map_palette.inc",
            "resources/map_palette.cpp",
            vec![
                One("MapPalette::MapPalette()"),
                One("MapPalette::~MapPalette() {"),
                One("inline BOOL MapPalette::func_init() {"),
                One("BOOL MapPalette::load("),
                One("RefPtr<Resource<MapNames> > MapPaletteTable::create("),
                One("void MapPalette::freeFileData() {"),
                One("void MapPalette::onLoaded() {}"),
                One("void MapPalette::onLastUser() {}"),
                One("void MapPalette::onFirstUser() {}"),
            ],
        ),
        extract(
            "m7_map_rect.inc",
            "graphics/visual2d_tile_map_context.h",
            vec![
                One("struct MapRect {"),
                One("struct Visual2dTileMapContext : VisualContext {"),
            ],
        ),
        extract(
            "m7_bg_control.inc",
            "vendor/NitroSDK/include/nitro/gx/gx_bgcnt.h",
            vec![Typedef {
                name: "GXBg01Control",
                field: None,
            }],
        ),
        M3Extract {
            include: "m7_tile_map.inc",
            file: tile_map,
            // In an order in which each is defined before it is called.
            cuts: vec![
                Function("packBgOffset"),
                Function("initTileMap"),
                Function("showTileMap"),
                Function("clearTileMap"),
                Function("hideTileMap"),
                One("Visual2dTileMapContext::Visual2dTileMapContext("),
                One("Visual2dTileMapContext::~Visual2dTileMapContext() {"),
                Function("clampPosition"),
                Function("splitRect"),
                Function("wrapPosition"),
                Function("getUpdateRects"),
                Function("wrapRectOrOffMap"),
                Function("releaseTiles"),
                Function("placeTiles"),
                Function("updateTileMap"),
                Function("flushTileMap"),
            ],
            edits: vec![
                widened("self", 3),
                (
                    Edit::Token {
                        from: "0x68",
                        to: "((u8*)self->rects - (u8*)self)",
                        count: 1,
                    },
                    "the rectangles by their byte offset in the DS's layout of the context",
                ),
            ],
        },
        // ---- cells ----
        extract(
            "m7_oam.inc",
            "vendor/NitroSDK/include/nitro/gx/g2_oam.h",
            vec![
                Typedef {
                    name: "GXOamAttr",
                    field: Some(("u16", "attr0")),
                },
                Typedef {
                    name: "GXOamAffine",
                    field: None,
                },
            ],
        ),
        extract(
            "m7_cell_types.inc",
            sprite,
            vec![
                One("struct NNSG2dCellVramTransferData {"),
                One("struct NNSG2dVramTransferData {"),
                One("struct NNSG2dCellData {"),
                One("struct NNSG2dCellBoundingRectS16 {"),
                One("struct NNSG2dCellDataWithBR {"),
                One("struct NNSG2dCellDataBank {"),
                One("struct NNSG2dCharacterData {"),
                One("struct NNSG2dPaletteData {"),
                One("static inline BOOL NNS_G2dCellHasBR("),
            ],
        ),
        extract(
            "m7_sprite_context.inc",
            "graphics/visual2d_sprite_context_fast.h",
            vec![One("struct Visual2dSpriteContextFast : VisualContext {")],
        ),
        M3Extract {
            include: "m7_cells.inc",
            file: sprite,
            cuts: vec![
                One("struct VramTransfer {"),
                One("s16 objHeights[16] ="),
                One("s16 objWidths[16] ="),
                One("u32 oamCountSub ="),
                One("u32 oamCountMain ="),
                One("u32 affineCountMain;"),
                One("std::vector<VramTransfer> vramTransfers;"),
                One("u32 affineCountSub;"),
                One("u32 objCharShift[2];"),
                One("static inline void func_push("),
                One("Visual2dSpriteContextFast::Visual2dSpriteContextFast("),
                One("Visual2dSpriteContextFast::~Visual2dSpriteContextFast() {"),
                One("void Visual2dSpriteContextFast::loadPalette() {"),
                One("void Visual2dSpriteContextFast::loadChars() {"),
                One("void Visual2dSpriteContextFast::loadCells() {"),
                One("void Visual2dSpriteContextFast::allocVram("),
                One("void Visual2dSpriteContextFast::freeVram() {"),
                One("BOOL Visual2dSpriteContextFast::isOffScreen("),
                One("void Visual2dSpriteContextFast::getCellChars("),
                One("NNSG2dCellDataWithBR* Visual2dSpriteContextFast::getCell() {"),
                One("void Visual2dSpriteContextFast::drawCell() {"),
            ],
            edits: vec![widened("chars", 1), widened("chr", 1)],
        },
        extract(
            "m7_bitmap.inc",
            "graphics/visual2d_tile_map_context_extended.cpp",
            vec![Function("bitmapBgDrawSprite"), Function("bitmapBgGetPixel")],
        ),
        // ---- the editor's pictures of the pieces ----
        extract(
            "m7_editor_folder.inc",
            "overlay2/ov002_editor_ui.cpp",
            vec![
                One("struct EditorFolder {"),
                One("static const char* editorBlockCellNames[3] ="),
                One("static const char* editorPaletteNames[3] ="),
                One("extern \"C\" void editorUiShowFolder("),
            ],
        ),
        extract(
            "m7_node_cell.inc",
            factory,
            vec![
                One("static inline void setCell("),
                One("void setNodeSpriteCell("),
            ],
        ),
        // ---- sounds ----
        extract(
            "m7_fx_whole.inc",
            "vendor/NitroSDK/include/nitro/fx/fx.h",
            vec![One("SDK_INLINE s32 FX_Whole(fx32 v)")],
        ),
        extract(
            "m7_snd_types.inc",
            "vendor/NitroSDK/include/nitro/snd/common/data.h",
            vec![Typedef {
                name: "SNDBinaryFileHeader",
                field: None,
            }],
        ),
        // The DS's version, whose loop points count words; the one for tools has u32 loop points in samples.
        extract(
            "m7_snd_wave.inc",
            "vendor/NitroSDK/include/nitro/snd/common/exchannel.h",
            vec![Typedef {
                name: "SNDWaveParam",
                field: Some(("u16", "loopstart")),
            }],
        ),
        extract(
            "m7_snd_instruments.inc",
            "vendor/NitroSDK/include/nitro/snd/common/bank.h",
            vec![
                EveryLine("#define SND_INST_KEYSPLIT_MAX", 1),
                plain("SNDInstType"),
                plain("SNDWaveData"),
                plain("SNDInstParam"),
                plain("SNDInstData"),
                plain("SNDKeySplit"),
                plain("SNDDrumSet"),
            ],
        ),
        extract(
            "m7_snd_info.inc",
            "vendor/NitroSDK/include/nitro/snd/common/work.h",
            vec![plain("SNDPlayerInfo"), plain("SNDTrackInfo")],
        ),
        extract(
            "m7_snd_record.inc",
            "vendor/nns_g3d/include/nnsys/snd/seqdata.h",
            vec![plain("NNSSndSeqParam")],
        ),
        extract(
            "m7_snd_bank.inc",
            "vendor/NitroSDK/src/snd/common/src/snd_bank.c",
            vec![
                EveryLine("#define SNDi_LockMutex()", 1),
                EveryLine("#define SNDi_UnlockMutex()", 1),
                EveryLine("#define HW_MAIN_MEM", 1),
                Function("MI_ReadByte"),
                One("BOOL SND_ReadInstData("),
                One("const SNDWaveData *SND_GetWaveDataAddress("),
            ],
        ),
        M3Extract {
            include: "m7_sound_system.inc",
            file: "sound/sound_system.cpp",
            cuts: vec![Whole],
            edits: vec![widened("captureBuffer", 1)],
        },
        extract(
            "m7_audio_manager.inc",
            manager,
            vec![
                One("struct VolumeFade {"),
                One("struct AudioManagerImpl {"),
                One("static inline SoundBankNames* soundBankNamesGetInstance() {"),
                One("static inline SoundEffectNames* soundEffectNamesGetInstance() {"),
                One("extern \"C\" void audioManagerLoadMenuSounds("),
                One("extern \"C\" void audioManagerLoadEditorSounds("),
                One("extern \"C\" void audioManagerLoadRaceSounds("),
            ],
        ),
        extract(
            "m7_environment_names.inc",
            "race/race_setup.cpp",
            vec![
                EveryLine("static const char* s_tbl_020e14b4[", 1),
                One("extern \"C\" const char* raceSetupGetEnvironmentName("),
            ],
        ),
        extract(
            "m7_horn.inc",
            "core/in_game_mode.cpp",
            vec![EveryLine("s32 horn = ", 1)],
        ),
    ]
}

/// Our glue for M8's saves (see docs/oracle.md, "M8"). Its packed tracks are read and written by the M4 glue.
const M8_GLUE_SOURCES: &[&str] = &["cpp/saves_harness.cpp"];

/// Game files that glue `#include`s whole from the checkout (tracked so that edits trigger a rebuild).
const M8_WHOLE_FILES: &[&str] = &[
    "io/save_tables.h",
    "io/save_tables_load.cpp",
    "io/save_tables_save_check.cpp",
    "io/saved_track_slots.cpp",
    "io/shop_locks.cpp",
    "io/profile.cpp",
    "io/profile.h",
    "menus/string_helpers.h",
];

/// What it takes out of the checkout besides whole files.
fn m8_extracts() -> Vec<M3Extract> {
    use Cut::One;
    let extract = |include, file, cuts| M3Extract {
        include,
        file,
        cuts,
        edits: Vec::new(),
    };
    vec![
        extract(
            "m8_strings.inc",
            "menus/text_table.cpp",
            vec![
                One("u32 stringLength("),
                One("void copyString("),
                One("int compareStrings("),
            ],
        ),
        // Not whole: getMedals jumps over an initialisation, which mwcc allows and C++ does not.
        extract(
            "m8_profile_progress.inc",
            "io/profile_progress.cpp",
            vec![
                One("ProfileProgress::ProfileProgress() {"),
                One("void ProfileProgress::reset() {"),
                One("void SaveReader::readBytes("),
                One("void ProfileProgress::load("),
                One("void SaveWriter::writeBytes("),
                One("void ProfileProgress::save("),
                One("u32 ProfileProgress::vf5() {"),
            ],
        ),
        extract(
            "m8_track_info.inc",
            "race/track_info.cpp",
            vec![
                One("TrackInfo::TrackInfo()"),
                One("void TrackInfo::copyFrom("),
                One("BOOL TrackInfo::isValidated() {"),
                One("void TrackInfo::setAuthorTime("),
                One("void TrackInfo::setAuthorRetries("),
            ],
        ),
        // Not whole: it declares the slot table's functions with other types than their definitions have.
        extract(
            "m8_saved_tracks.inc",
            "io/saved_tracks.cpp",
            vec![
                One("SavedTracks* savedTracks;"),
                One("int SavedTracks::loadHeaders() {"),
                One("int SavedTracks::savedCount() {"),
                One("void SavedTracks::getInfo("),
                One("u8* SavedTracks::readTrack("),
                One("u8* SavedTracks::readCopy("),
                One("void SavedTracks::storeTrack("),
                One("int SavedTracks::writeTrack() {"),
                One("int SavedTracks::repairCopy() {"),
                One("void SavedTracks::deleteTrack("),
                One("void SavedTracks::parseInfo("),
                One("u32 SavedTracks::readU32("),
            ],
        ),
    ]
}

/// Our glue for M10 (see docs/oracle.md, "M10"): whole race updates.
const SIM_GLUE_SOURCES: &[&str] = &["cpp/sim_race.cpp"];

/// Game files the M10 glue `#include`s whole from the checkout (tracked so that edits trigger a rebuild).
const SIM_WHOLE_FILES: &[&str] = &[
    "car/car_physics.cpp",
    "car/car_physics.h",
    "car/car_params.h",
    "car/car_wheel.cpp",
    "car/vehicle_config.h",
    "collision/checkpoint_trigger_part.cpp",
    "collision/collision_grid.cpp",
    "collision/collision_grid.h",
    "collision/collision_mesh.h",
    "collision/collision_shape.cpp",
    "collision/collision_shape.h",
    "collision/fx_vec3.h",
    "collision/fx_vec3_impl.h",
    "collision/matrix_math.h",
    "collision/trigger.cpp",
    "collision/trigger.h",
    "collision/trigger_plane.cpp",
    "collision/trigger_plane.h",
    "core/game_state.h",
    "core/input.h",
    "core/random_generators.cpp",
    "core/random_generators.h",
    "core/ref_counted.h",
    "core/startup_globals.h",
    "core/timer.h",
    "overlay2/ov002_editor_grid_decls.h",
    "overlay2/ov002_gearbox.cpp",
    "overlay2/ov002_gearbox.h",
    "overlay2/ov002_local_player.h",
    "overlay2/ov002_player.h",
    "overlay2/ov002_race_track.h",
    "overlay2/ov002_track_object_setup.h",
    "overlay2/ov002_trigger_list.h",
    "race/car_recording.h",
    "race/race_setup.h",
    "race/race_state.h",
    "race/recording_manager.h",
];

/// What the M10 glue takes out of the checkout besides whole files (docs/oracle.md, "M10"). It also uses extracts of
/// [`m4_extracts`], [`m5_extracts`] and [`m6_extracts`].
fn sim_extracts() -> Vec<M3Extract> {
    use Cut::{EveryLine, One, Whole};
    const MATRICES: &str = "two matrix pointers passed as u32";
    let world = "collision/collision_world.cpp";
    let race_track = "overlay2/ov002_race_track.cpp";
    let extract = |include, file, cuts| M3Extract {
        include,
        file,
        cuts,
        edits: Vec::new(),
    };
    let matrices = || {
        (
            Edit::InList {
                name: "transformMeshFromOriginal",
                from: "u32",
                to: "uintptr_t",
                count: 2,
            },
            MATRICES,
        )
    };
    vec![
        // ---- the pad ----
        extract(
            "sim_pad_keys.inc",
            "vendor/NitroSDK/include/nitro/pad/common/pad.h",
            vec![EveryLine("#define PAD_KEY_", 4)],
        ),
        extract(
            "sim_pad_touch.inc",
            "core/pad_touch_input.cpp",
            vec![
                One("struct PadTouchInput : Input {"),
                One("PadTouchInput::PadTouchInput()"),
                One("PadTouchInput::~PadTouchInput() {"),
                One("void PadTouchInput::update() {"),
                One("BOOL PadTouchInput::isHeld(int mask) {"),
                One("void PadTouchInput::ignoreUntilReleased(int mask) {"),
                One("BOOL PadTouchInput::isPressed(int mask) {"),
            ],
        ),
        extract(
            "sim_pad_input.inc",
            "core/pad_input.cpp",
            vec![
                One("void padInputUpdate(PadInput* self) {"),
                One("void padInputSetKeys("),
            ],
        ),
        // ---- collision ----
        M3Extract {
            include: "sim_collision_world_h.inc",
            file: "collision/collision_world.h",
            cuts: vec![Whole],
            edits: vec![
                matrices(),
                (
                    Edit::Local {
                        name: "hitOut",
                        from: "u32",
                        to: "uintptr_t",
                    },
                    "a pointer kept in a u32",
                ),
            ],
        },
        extract(
            "sim_collision_world.inc",
            world,
            vec![
                One("struct Plane3dPrimitive : PlaneShape {"),
                One("CollisionShape* CollisionWorld::createPlane("),
                One("CollisionShape* CollisionWorld::createTrimesh("),
                One("BOOL CollisionWorld::castSegment("),
                One("void CollisionWorld::setQueryMasks("),
                One("void CollisionWorld::queueSegment("),
                One("BOOL CollisionWorld::castQueuedSegments() {"),
                One("void CollisionWorld::addShape("),
                One("void CollisionWorld::removeShape("),
            ],
        ),
        extract(
            "sim_query_box.inc",
            "collision/collision_mesh.cpp",
            vec![
                One("static inline void collisionMeshQueryBox_resize("),
                One("extern \"C\" void collisionMeshQueryBox("),
            ],
        ),
        M3Extract {
            include: "sim_trimesh.inc",
            file: "collision/trimesh_primitive.cpp",
            cuts: vec![
                One("static inline CollisionVertex subVertexFromPoint("),
                One("BOOL TrimeshPrimitive::intersectQueuedSegments("),
            ],
            edits: vec![(
                Edit::AssignedCast {
                    member: "hitOut",
                    from: "u32",
                    to: "uintptr_t",
                },
                "a pointer kept in a u32",
            )],
        },
        // ---- the car, the recording ----
        extract(
            "sim_vehicle_config.inc",
            "car/vehicle_config.cpp",
            vec![
                One("VehicleConfig::~VehicleConfig() {"),
                One("const CarParams* VehicleConfig::getCarParams("),
                One("CarPhysics* VehicleConfig::createCar("),
                One("void VehicleConfig::updateCars() {"),
                One("BOOL VehicleConfig::getSurfaceParams("),
            ],
        ),
        extract(
            "sim_recording_manager.inc",
            "race/recording_manager.cpp",
            vec![
                One("void RecordingManager::allocBuffer() {"),
                One("void RecordingManager::startRecordingIn("),
                One("void RecordingManager::startRecording() {"),
                One("void RecordingManager::stepRecording() {"),
                One("u8* RecordingManager::getSharedBuffer("),
            ],
        ),
        // ---- the players ----
        extract(
            "sim_local_player.inc",
            "overlay2/ov002_local_player.cpp",
            vec![
                One("void LocalPlayer::setFinishTime("),
                One("void LocalPlayer::applyControls() {"),
                One("void LocalPlayer::setActive("),
                One("s32 LocalPlayer::isInAir() {"),
                One("void localPlayerPassCheckpoint("),
            ],
        ),
        extract(
            "sim_local_player_update.inc",
            "car/local_player_update.cpp",
            vec![
                One("static inline fx32 distanceBetween("),
                One("static inline const FxVec3& getLocalPlayerPosition("),
                One("void LocalPlayer::update(int frames) {"),
            ],
        ),
        extract(
            "sim_player_manager.inc",
            "overlay2/ov002_player_manager.cpp",
            vec![
                One("bool playerIndexLess(PlayerView* a, PlayerView* b) {"),
                One("void playerManagerStartAll("),
                One("void playerManagerResetAll("),
                One("void playerManagerUpdateAll("),
                One("PlayerView* playerManagerGetLocalPlayer("),
                One("PlayerView* playerManagerGetGhost("),
                One("void playerManagerUpdateDistances("),
            ],
        ),
        // ---- the HUD's clock ----
        extract(
            "sim_hud_timer.inc",
            "overlay2/ov002_hud_timer.cpp",
            vec![
                One("void hudTimerReset("),
                One("void HudTimer::setShown("),
                One("void HudTimer::update("),
                One("void hudTimerBlink("),
                One("void HudTimer::setTime("),
                One("void hudTimerSetCountUp("),
                One("void hudTimerSetCountDown("),
                One("void hudTimerStart("),
                One("void hudTimerStop("),
            ],
        ),
        extract(
            "sim_race_hud.inc",
            "overlay2/ov002_race_hud.cpp",
            vec![
                One("void raceHudRestart("),
                One("void raceHudOnFinish("),
                One("void raceHudUpdate(RaceHud* self, int frames) {"),
                One("void raceHudReset("),
            ],
        ),
        // ---- the race ----
        M3Extract {
            include: "sim_trigger_list.inc",
            file: "overlay2/ov002_trigger_list.cpp",
            cuts: vec![Whole],
            edits: vec![(
                Edit::Token {
                    from: "0x94",
                    to: "TMDS_PLAYER_VELOCITY",
                    count: 2,
                },
                "a view of the player with the DS's byte offset of its velocity (once in the code, once in a comment)",
            )],
        },
        extract(
            "sim_track_scene.inc",
            "overlay2/ov002_track_scene.cpp",
            vec![One("extern \"C\" void trackSceneSetStartPoint(")],
        ),
        M3Extract {
            include: "sim_track_piece.inc",
            file: "overlay2/ov002_track_piece.cpp",
            cuts: vec![
                One("extern \"C\" BOOL trackPieceIsStart("),
                One("extern \"C\" BOOL trackPieceIsMultilap("),
                One("extern \"C\" void trackPieceSetCollision("),
            ],
            edits: vec![matrices()],
        },
        M3Extract {
            include: "sim_race_track.inc",
            file: race_track,
            cuts: vec![
                One("static inline s32 maxFarCullCount() {"),
                One("static inline s32 roundFx32(fx32 v) {"),
                One("static inline TrackPiece* findStartPiece("),
                One("static inline s32 indexOfPiece("),
                One("static inline s32 followedPlayerIndex("),
                One("static inline CameraManager* getCameraManager() {"),
                One("struct PlayerPtrBox {"),
                One("void raceTrackResetToStart(RaceTrack* self) {"),
                One("s32 raceTrackGetFollowedPlayer("),
                One("void raceTrackResetWithHud("),
                One("void raceTrackOnCheckpoint("),
                One("void raceTrackOnFinishLine("),
                One("BOOL raceTrackIsPieceNear("),
                One("BOOL raceTrackSetCurrentPieceAt("),
                One("TrackPiece* raceTrackSetCurrentPiece("),
                One("void raceTrackUpdate("),
                One("s32 raceTrackIndexOf("),
                One("void raceTrackRestart("),
                One("TrackPiece* raceTrackGetStart("),
            ],
            edits: vec![(
                Edit::Indexing {
                    function: "raceTrackSetCurrentPiece",
                    member: "nearPieces",
                    index: Some("slot"),
                    with: "tmdsNearSlot",
                    count: 1,
                },
                "a sixth near piece is written to nearPieces[255], outside the object: the glue ends the run there",
            )],
        },
        extract(
            "sim_race_state.inc",
            "race/race_state.cpp",
            vec![
                One("static inline int RAD_TO_IDX(fx32 rad) {"),
                EveryLine("#define RotY(", 1),
                One("RaceState::RaceState(u32 index_)"),
                One("RaceState::~RaceState() {"),
                One("void RaceState::enter("),
                One("void RaceState::restart("),
                One("void RaceState::update("),
                One("void RaceState::onFinishLine("),
                One("void RaceState::onCheckpoint("),
                One("void RaceState::updateCountdown() {"),
                One("void RaceState::setRespawnPoint("),
            ],
        ),
        extract(
            "sim_update_race.inc",
            "race/update_race.cpp",
            vec![
                One("static inline void clearNearPieces("),
                One("static inline PlayerView* getPlayer("),
                One("extern \"C\" void updateRace("),
            ],
        ),
        extract(
            "sim_race_mode.inc",
            "overlay2/ov002_race_mode_race.cpp",
            vec![
                One("struct RaceModeRace : RaceState {"),
                One("RaceModeRace::RaceModeRace()"),
                One("void RaceModeRace::enter("),
                One("void RaceModeRace::update("),
            ],
        ),
        extract(
            "sim_quick_race.inc",
            "race/quick_race.cpp",
            vec![
                One("struct QuickRace : RaceState {"),
                One("QuickRace::QuickRace()"),
                One("void QuickRace::enter("),
                One("void QuickRace::update("),
                One("BOOL QuickRace::canRestart() {"),
            ],
        ),
        extract(
            "sim_platform_race.inc",
            "race/platform_race.cpp",
            vec![
                One("struct PlatformRace : RaceState {"),
                One("PlatformRace::PlatformRace()"),
                One("void PlatformRace::enter("),
                One("void PlatformRace::update("),
                One("void PlatformRace::restart("),
                One("BOOL PlatformRace::canRestart() {"),
            ],
        ),
        extract(
            "sim_test_drive_struct.inc",
            "overlay2/ov002_editor_test_drive.h",
            vec![One("struct EditorTestDrive : RaceState {")],
        ),
        extract(
            "sim_test_drive_can_restart.inc",
            "editor/track_editor.cpp",
            vec![One("BOOL EditorTestDrive::canRestart() {")],
        ),
        extract(
            "sim_test_drive.inc",
            "overlay2/ov002_editor_test_drive.cpp",
            vec![
                One("EditorTestDrive::EditorTestDrive()"),
                One("EditorTestDrive::~EditorTestDrive() {"),
                One("void EditorTestDrive::restart("),
                One("void EditorTestDrive::startTestDrive() {"),
                One("void editorTestDriveSetStart("),
                One("void EditorTestDrive::update("),
                One("void EditorTestDrive::onCheckpoint("),
                One("void EditorTestDrive::onFinishLine("),
                One("void EditorTestDrive::leave("),
            ],
        ),
        extract(
            "sim_puzzle_test_drive.inc",
            "race/puzzle_test_drive.cpp",
            vec![
                One("struct PuzzleTestDrive : EditorTestDrive {"),
                One("PuzzleTestDrive::PuzzleTestDrive() {"),
                One("PuzzleTestDrive::~PuzzleTestDrive() {"),
                One("void PuzzleTestDrive::restart("),
                One("void PuzzleTestDrive::startTestDrive() {"),
                One("void PuzzleTestDrive::leave("),
                One("void PuzzleTestDrive::update("),
                One("void PuzzleTestDrive::onCheckpoint("),
                One("void PuzzleTestDrive::onFinishLine("),
            ],
        ),
    ]
}

/// Builds the M10 reference (whole race updates) into the static library `tmds_oracle_sim` (C++): the extracts of
/// [`sim_extracts`] cut into `$OUT_DIR/sim/`, those of M4 to M6 it shares, the files of [`SIM_WHOLE_FILES`] included from the
/// checkout, and our glue, in the namespace `tmds_sim`. Include order: `shim/sim` first, then as for M5; compiler settings as for
/// M4, but optimised: runs of millions of updates are compared. Nothing is written into this repository.
fn build_sim(src: &Path, manifest: &Path, out_dir: &Path) {
    let sets = [
        (sim_extracts(), "sim"),
        (m6_extracts(), "m6"),
        (m5_extracts(), "m5"),
        (m4_extracts(), "m4"),
    ];
    let missing: Vec<String> = sets
        .iter()
        .flat_map(|(extracts, _)| extracts.iter().map(|e| e.file))
        .chain(SIM_WHOLE_FILES.iter().copied())
        .filter(|p| !src.join(p).exists())
        .map(|p| src.join(p).display().to_string())
        .collect();
    assert!(
        missing.is_empty(),
        "TMDS_DECOMP_DIR is set but these M10 paths are missing: {}",
        missing.join(", ")
    );
    for file in SIM_WHOLE_FILES {
        println!("cargo::rerun-if-changed={}", src.join(file).display());
    }
    let mut build = cc::Build::new();
    build.cpp(true).opt_level(2);
    for shim in [
        "shim/sim",
        "shim/cars",
        "shim/tracks",
        "shim/g3d",
        "shim",
        "cpp",
    ] {
        build.include(manifest.join(shim));
    }
    for (extracts, name) in &sets {
        let dir = out_dir.join(name);
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("creating {}: {e}", dir.display()));
        write_extracts(extracts, src, &dir);
        build.include(dir);
    }
    for d in M5_INCLUDE_DIRS {
        build.include(src.join(d));
    }
    build
        .include(src.join(SDK_INCLUDE_DIR))
        .define("SDK_FROM_TOOL", None);
    for file in SIM_GLUE_SOURCES {
        build.file(manifest.join(file));
    }
    build.warnings(false);
    if build.get_compiler().is_like_msvc() {
        build
            .flag("/EHs")
            .flag("/bigobj")
            .define("_CRT_SECURE_NO_WARNINGS", None)
            .define("NOMINMAX", None);
    } else {
        build
            .flag("-fsigned-char")
            .flag("-fwrapv")
            .flag("-fno-strict-aliasing")
            .flag_if_supported("-fpermissive");
    }
    build.compile("tmds_oracle_sim");
}

/// Game files the cameras' glue `#include`s whole from the checkout (tracked so that edits trigger a rebuild).
const CAMERA_WHOLE_FILES: &[&str] = &[
    "collision/fx_vec3.h",
    "collision/fx_vec3_impl.h",
    "collision/matrix_math.cpp",
    "overlay2/ov002_camera_manager.h",
    "race/camera_controller.cpp",
    "race/camera_controller.h",
];

/// The camera classes, each a game file and a unit of its own, with the class in it.
const CAMERA_CLASSES: &[(&str, &str)] = &[
    ("race/chase1_camera.cpp", "Chase1Camera"),
    ("race/chase2_camera.cpp", "Chase2Camera"),
    ("overlay2/ov002_car_mounted_camera.cpp", "CarMountedCamera"),
    ("race/pull_back_camera.cpp", "PullBackCamera"),
    ("race/spring_camera.cpp", "SpringCamera"),
    ("overlay2/ov002_static_camera.cpp", "StaticCamera"),
];

/// Of the game's camera manager: the classes as it sees them, its constructor and destructor, the order of the cameras, switching, fading, blending
/// and the field of view.
fn camera_extracts() -> Vec<M3Extract> {
    use Cut::One;
    vec![M3Extract {
        include: "cameras_manager.inc",
        file: "overlay2/ov002_camera_manager.cpp",
        cuts: vec![
            One("struct Chase1Camera : CameraController {"),
            One("struct Chase2Camera : CameraController {"),
            One("struct CarMountedCamera : CameraController {"),
            One("struct PullBackCamera : CameraController {"),
            One("struct SpringCamera : CameraController {"),
            One("struct StaticCamera : CameraController {"),
            One("static const s32 cameraSwitchCycle[3]"),
            One("static inline s32 getCamKind("),
            One("CameraManager::CameraManager()"),
            One("CameraManager::~CameraManager() {"),
            One("void cameraManagerUpdate(CameraManager* self, const CameraTarget* target"),
            One("void cameraManagerActivate(CameraManager* self, s32 kind, BOOL instant"),
            One("void cameraManagerSwitchTo(CameraManager* self, s32 kind, BOOL reset) {"),
            One("void cameraManagerFadeTo(CameraManager* self, s32 kind, fx32 speed) {"),
            One("void cameraManagerUpdateFov(CameraManager* self, fx32 defaultFov) {"),
        ],
        edits: Vec::new(),
    }]
}

/// Writes the units of the camera classes: our glue's header, the game's file, and what lets the manager's unit use the class.
fn write_camera_units(dir: &Path) -> Vec<PathBuf> {
    let base = [("race/camera_controller.cpp", None)].into_iter();
    let classes = CAMERA_CLASSES.iter().map(|(f, c)| (*f, Some(*c)));
    let write = |(file, class): (&str, Option<&str>)| {
        let more = class.map_or(String::new(), |c| {
            // Whoever sees only a declaration needs the destructor from here, also where it is inline.
            let mut more = format!(
                "unsigned sizeOf{c}() {{ return sizeof({c}); }}\nvoid use{c}(struct {c}* c) {{ c->{c}::~{c}(); }}\n"
            );
            if c == "CarMountedCamera" {
                more += "void setLoopMode(CameraController* camera, int on) { static_cast<CarMountedCamera*>(camera)->loopMode = (u8)on; }\n";
            }
            more
        });
        let name = file.replace('/', "_");
        let path = dir.join(format!("unit_{name}"));
        let text = format!(
            "#include \"cameras_game.h\"\nnamespace tmds_cameras {{\n#include \"{file}\"\n{more}}}\n"
        );
        std::fs::write(&path, text).unwrap_or_else(|e| panic!("writing {}: {e}", path.display()));
        path
    };
    base.chain(classes).map(write).collect()
}

/// Builds the cameras of a race into the static library `tmds_oracle_cameras` (C++): the camera classes included from the checkout, the
/// manager's code cut into `$OUT_DIR/cameras/`, and our glue, in the namespace `tmds_cameras`. Include order and compiler settings as
/// for M5, whose fixed-point library it uses. Nothing is written into this repository.
fn build_cameras(src: &Path, manifest: &Path, out_dir: &Path) {
    let sets = [
        (camera_extracts(), "cameras"),
        (m5_extracts(), "m5"),
        (m4_extracts(), "m4"),
    ];
    let missing: Vec<String> = sets
        .iter()
        .flat_map(|(extracts, _)| extracts.iter().map(|e| e.file))
        .chain(CAMERA_WHOLE_FILES.iter().copied())
        .chain(CAMERA_CLASSES.iter().map(|(file, _)| *file))
        .filter(|p| !src.join(p).exists())
        .map(|p| src.join(p).display().to_string())
        .collect();
    assert!(
        missing.is_empty(),
        "TMDS_DECOMP_DIR is set but these paths of the cameras are missing: {}",
        missing.join(", ")
    );
    let classes = CAMERA_CLASSES.iter().map(|(file, _)| file);
    for file in CAMERA_WHOLE_FILES.iter().chain(classes) {
        println!("cargo::rerun-if-changed={}", src.join(file).display());
    }
    let mut build = cc::Build::new();
    build.cpp(true);
    for shim in ["shim/cars", "shim/tracks", "shim/g3d", "shim", "cpp"] {
        build.include(manifest.join(shim));
    }
    for (extracts, name) in &sets {
        let dir = out_dir.join(name);
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("creating {}: {e}", dir.display()));
        write_extracts(extracts, src, &dir);
        build.include(dir);
    }
    for d in M5_INCLUDE_DIRS {
        build.include(src.join(d));
    }
    build
        .include(src.join(SDK_INCLUDE_DIR))
        .define("SDK_FROM_TOOL", None)
        .file(manifest.join("cpp/cameras_harness.cpp"))
        .file(manifest.join("cpp/cameras_math.cpp"))
        .files(write_camera_units(&out_dir.join("cameras")))
        .warnings(false);
    if build.get_compiler().is_like_msvc() {
        build
            .flag("/EHs")
            .define("_CRT_SECURE_NO_WARNINGS", None)
            .define("NOMINMAX", None);
    } else {
        build
            .flag("-fsigned-char")
            .flag("-fwrapv")
            .flag("-fno-strict-aliasing")
            .flag_if_supported("-fpermissive");
    }
    build.compile("tmds_oracle_cameras");
}

fn main() {
    println!("cargo::rustc-check-cfg=cfg(tmds_oracle_game)");
    println!("cargo::rerun-if-env-changed=TMDS_DECOMP_DIR");
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=shim");
    println!("cargo::rerun-if-changed=cpp");

    let Some(decomp) = env::var_os("TMDS_DECOMP_DIR").filter(|v| !v.is_empty()) else {
        println!(
            "cargo::warning=TMDS_DECOMP_DIR is not set: the game-code oracle is not built and its tests will fail \
             if run (they are #[ignore]d by default)"
        );
        return;
    };
    let src = PathBuf::from(decomp).join("src");
    let missing: Vec<PathBuf> = GAME_SOURCES
        .iter()
        .chain(GAME_HEADERS)
        .chain(GAME_EXTRACTS.iter().map(|(file, _, _)| file))
        .map(|p| src.join(p))
        .filter(|p| !p.is_file())
        .collect();
    if !missing.is_empty() {
        // The variable was set on purpose, so a wrong path is an error rather than a silent skip.
        panic!(
            "TMDS_DECOMP_DIR is set but these decompilation files are missing: {}",
            missing
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }

    // Never fall back to "", which would write the extracts into the crate's directory.
    let manifest =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo sets CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"));
    assert!(
        out_dir.is_absolute() && out_dir != manifest && !manifest.starts_with(&out_dir),
        "OUT_DIR {} must be Cargo's build directory, not the crate's",
        out_dir.display()
    );
    assert_untracked(&manifest, &out_dir);
    for (file, first_line, include) in GAME_EXTRACTS {
        let path = src.join(file);
        println!("cargo::rerun-if-changed={}", path.display());
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("reading {}: {e}", path.display()));
        let extract = extract_definition(&text, first_line).unwrap_or_else(|| {
            panic!(
                "{}: expected exactly one definition starting with {first_line:?} (with balanced braces)",
                path.display()
            )
        });
        // `#line` keeps compiler messages pointing at the game's file and line.
        let generated = format!(
            "#line {} \"{}\"\n{}\n",
            extract.line,
            path.display()
                .to_string()
                .replace('\\', "/")
                .replace('"', "\\\""),
            extract.body
        );
        std::fs::write(out_dir.join(include), generated)
            .unwrap_or_else(|e| panic!("writing {include}: {e}"));
    }

    // First: single-pass linkers resolve a static library's references only from libraries after it, and the track
    // glue uses `normalizePath` (tmds_oracle_game), the name tables (tmds_oracle_m3) and the game's Lua.
    // The car glue uses all of those and the track glue's fixed-point library, so it is built before that; the ghosts'
    // race uses the car glue. The texts, pictures and sounds use the fixed-point library, the name tables and Lua.
    // The saves use only the entry points' fault text of those.
    // The whole race update uses the car glue, the ghosts' fixed-point library and `normalizePath`.
    // The cameras use the car glue's fixed-point library.
    build_cameras(&src, &manifest, &out_dir);
    build_sim(&src, &manifest, &out_dir);
    build_m8(&src, &manifest, &out_dir);
    build_m7(&src, &manifest, &out_dir);
    build_m6(&src, &manifest, &out_dir);
    build_m5(&src, &manifest, &out_dir);
    build_m4(&src, &manifest, &out_dir);

    let mut build = cc::Build::new();
    build
        .cpp(true)
        .include(manifest.join("shim"))
        .include(&out_dir);
    for dir in GAME_INCLUDE_DIRS {
        build.include(src.join(dir));
    }
    for file in GAME_SOURCES {
        let path = src.join(file);
        println!("cargo::rerun-if-changed={}", path.display());
        build.file(path);
    }
    for file in GAME_HEADERS {
        println!("cargo::rerun-if-changed={}", src.join(file).display());
    }
    for file in GLUE_SOURCES {
        build.file(manifest.join(file));
    }
    // The decompiled code is written for mwcc; its warnings are expected and not ours to fix.
    build.warnings(false);
    configure_compiler(&mut build);
    build.compile("tmds_oracle_game");

    // Before the Lua library: g3d's kernel.c calls `FX_Div`, which the Lua library's `cpp/nitro_fx.c` defines, and
    // single-pass linkers (GNU ld) resolve a static library's references only from libraries listed after it.
    build_g3d(&src, &manifest, &out_dir);
    build_m3(&src, &manifest, &out_dir);
    build_lua(&src, &manifest, &out_dir);
    println!("cargo::rustc-cfg=tmds_oracle_game");
}

/// Stops the build when `OUT_DIR`, which gets game code, is inside the crate's directory and git does not ignore it (a
/// `CARGO_TARGET_DIR` there under a name that `.gitignore` does not list). Without git the answer is unknown: it stops too.
fn assert_untracked(manifest: &Path, out_dir: &Path) {
    let real = |p: &Path| {
        p.canonicalize()
            .unwrap_or_else(|e| panic!("resolving {}: {e}", p.display()))
    };
    if !real(out_dir).starts_with(real(manifest)) {
        return;
    }
    let ignored = std::process::Command::new("git")
        .arg("-C")
        .arg(manifest)
        .args(["check-ignore", "--quiet"])
        .arg(out_dir)
        .status();
    assert!(
        matches!(&ignored, Ok(status) if status.success()),
        "OUT_DIR {} is inside the crate and git does not ignore it (git check-ignore: {ignored:?}): game code would be \
         written among the tracked files; use another CARGO_TARGET_DIR",
        out_dir.display()
    );
}

/// Builds NitroSystem g3d (`$TMDS_DECOMP_DIR/src/vendor/nns_g3d`) for the host, as C, into the static library
/// `tmds_oracle_g3d`: the sources in [`G3D_SOURCES`] compiled in place, the definitions in [`G3D_EXTRACTS`] cut
/// into `$OUT_DIR/g3d/`, and our glue. Include order: our g3d shims, our base shims, the extracts, g3d's own
/// headers, then the SDK's (see [`SDK_INCLUDE_DIR`]). Nothing is written into this repository.
fn build_g3d(src: &Path, manifest: &Path, out_dir: &Path) {
    let g3d = src.join(G3D_DIR);
    let sdk = src.join(SDK_INCLUDE_DIR);
    let missing: Vec<PathBuf> = G3D_SOURCES
        .iter()
        .chain(G3D_EXTRACTS.iter().map(|(file, _, _, _)| file))
        .map(|p| g3d.join(p))
        .chain([g3d.join("include"), sdk.clone()])
        .filter(|p| !p.exists())
        .collect();
    assert!(
        missing.is_empty(),
        "TMDS_DECOMP_DIR is set but these g3d/SDK paths are missing: {}",
        missing
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    );
    let extract_dir = out_dir.join("g3d");
    std::fs::create_dir_all(&extract_dir)
        .unwrap_or_else(|e| panic!("creating {}: {e}", extract_dir.display()));
    let line_path = |path: &Path| {
        path.display()
            .to_string()
            .replace('\\', "/")
            .replace('"', "\\\"")
    };
    for (file, ret, name, include) in G3D_EXTRACTS {
        let path = g3d.join(file);
        println!("cargo::rerun-if-changed={}", path.display());
        let text = read_latin1(&path);
        let extract = extract_named_definition(&text, ret, name).unwrap_or_else(|| {
            panic!(
                "{}: expected exactly one definition of {name} with return type {ret:?} on the line before (with \
                 balanced braces)",
                path.display()
            )
        });
        let generated = format!(
            "#line {} \"{}\"\n{}\n",
            extract.line,
            line_path(&path),
            extract.body
        );
        write_latin1(&extract_dir.join(include), &generated);
    }

    // Every g3d source is compiled from a mirror in `$OUT_DIR/g3d/` (with a `#line` back to the checkout), the
    // transformations applied there.
    let mut used = vec![0usize; G3D_UNNAMED_PARAMETERS.len()];
    let mut mirrored = Vec::new();
    for file in G3D_SOURCES {
        let path = g3d.join(file);
        println!("cargo::rerun-if-changed={}", path.display());
        let mut text = read_latin1(&path);
        for (i, (target, function, ty)) in G3D_UNNAMED_PARAMETERS.iter().enumerate() {
            if target != file {
                continue;
            }
            let lines = text.lines().count();
            text = name_unnamed_parameter(&text, function, ty).unwrap_or_else(|| {
                panic!(
                    "{}: expected exactly one definition of {function} with exactly one unnamed parameter \
                     {ty:?}; the host transformation needs updating for this checkout",
                    path.display()
                )
            });
            assert_eq!(
                text.lines().count(),
                lines,
                "naming a parameter kept the line count"
            );
            used[i] += 1;
        }
        let dest = extract_dir.join(file);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)
                .unwrap_or_else(|e| panic!("creating {}: {e}", parent.display()));
        }
        write_latin1(&dest, &format!("#line 1 \"{}\"\n{text}", line_path(&path)));
        mirrored.push(dest);
    }
    for (i, (target, function, _)) in G3D_UNNAMED_PARAMETERS.iter().enumerate() {
        assert!(
            used[i] == 1,
            "naming the unnamed parameter of {function} in {target} was not applied"
        );
    }

    let mut build = cc::Build::new();
    build
        .cpp(false)
        .include(manifest.join("shim/g3d"))
        .include(manifest.join("shim"))
        .include(&extract_dir)
        .include(g3d.join("include"))
        .include(&sdk)
        .define("SDK_FROM_TOOL", None);
    for path in mirrored {
        build.file(path);
    }
    for file in G3D_GLUE_SOURCES {
        build.file(manifest.join(file));
    }
    // The NitroSystem code is written for mwcc; its warnings are expected and not ours to fix.
    build.warnings(false);
    let compiler = build.get_compiler();
    if compiler.is_like_msvc() {
        // mwcc accepts unnamed parameters in C function definitions (`u8*,` in kernel.c, basic.c, maya.c), which
        // is C23; MSVC takes them only with its latest C mode.
        build.flag("/std:clatest");
    } else {
        // The game's build: -char signed. Signed overflow wraps on the DS (maya.c's texture-matrix products).
        // Unnamed parameters in definitions (see above) are C23 (`-std=gnu2x` on GCC 9+ and Clang 9+).
        build
            .flag("-fsigned-char")
            .flag("-fwrapv")
            .flag_if_supported("-std=gnu2x");
    }
    build.compile("tmds_oracle_g3d");
}

/// Builds the M3 references (track pieces, `.hzc`, texts) into the static library `tmds_oracle_m3` (C++): the
/// extracts of [`m3_extracts`] cut into `$OUT_DIR/m3/`, the game files of [`M3_GAME_SOURCES`] compiled in place, and
/// our glue. Include order: our M3 shims (`shim/game`), our base shims, the extracts, the game's header
/// directories. Nothing is written into this repository.
fn build_m3(src: &Path, manifest: &Path, out_dir: &Path) {
    let extracts = m3_extracts();
    let missing: Vec<PathBuf> = M3_GAME_SOURCES
        .iter()
        .copied()
        .chain(extracts.iter().map(|e| e.file))
        .map(|p| src.join(p))
        .chain(M3_INCLUDE_DIRS.iter().map(|d| src.join(d)))
        .filter(|p| !p.exists())
        .collect();
    assert!(
        missing.is_empty(),
        "TMDS_DECOMP_DIR is set but these M3 paths are missing: {}",
        missing
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    );
    let dir = out_dir.join("m3");
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("creating {}: {e}", dir.display()));
    write_extracts(&extracts, src, &dir);

    let mut build = cc::Build::new();
    build
        .cpp(true)
        .include(manifest.join("shim/game"))
        .include(manifest.join("shim"))
        .include(&dir);
    for d in M3_INCLUDE_DIRS {
        build.include(src.join(d));
    }
    for file in M3_GAME_SOURCES {
        let path = src.join(file);
        println!("cargo::rerun-if-changed={}", path.display());
        build.file(path);
    }
    for file in M3_GLUE_SOURCES {
        build.file(manifest.join(file));
    }
    // The decompiled code is written for mwcc; its warnings (unknown pragmas among them) are not ours to fix.
    build.warnings(false);
    let compiler = build.get_compiler();
    if compiler.is_like_msvc() {
        build.flag("/EHsc").define("_CRT_SECURE_NO_WARNINGS", None);
    } else {
        // The game's build: -char signed. Signed overflow wraps on the DS.
        build.flag("-fsigned-char").flag("-fwrapv");
    }
    build.compile("tmds_oracle_m3");
}

/// Builds the M4 reference (tracks) into the static library `tmds_oracle_m4` (C++): the extracts of [`m4_extracts`] cut
/// into `$OUT_DIR/m4/`, the files of [`M4_WHOLE_FILES`] included from the checkout, and our glue. All of it lives in
/// the namespace `tmds_m4`, because M3 compiles some of the same game names against other stand-ins
/// (`shim/tracks/tmds_rename.h` renames the C-linkage ones). Include order: our track shims, the g3d shims (assertion
/// macros and empty section headers), our base shims, the extracts, the game's directories, and last the SDK's headers in
/// tool mode (as for g3d). Nothing is written into this repository.
fn build_m4(src: &Path, manifest: &Path, out_dir: &Path) {
    let extracts = m4_extracts();
    let missing: Vec<PathBuf> = extracts
        .iter()
        .map(|e| e.file)
        .chain(M4_WHOLE_FILES.iter().copied())
        .map(|p| src.join(p))
        .chain([src.join(SDK_INCLUDE_DIR)])
        .filter(|p| !p.exists())
        .collect();
    assert!(
        missing.is_empty(),
        "TMDS_DECOMP_DIR is set but these M4 paths are missing: {}",
        missing
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    );
    for file in M4_WHOLE_FILES {
        println!("cargo::rerun-if-changed={}", src.join(file).display());
    }
    let dir = out_dir.join("m4");
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("creating {}: {e}", dir.display()));
    write_extracts(&extracts, src, &dir);

    let mut build = cc::Build::new();
    build
        .cpp(true)
        .include(manifest.join("shim/tracks"))
        .include(manifest.join("shim/g3d"))
        .include(manifest.join("shim"))
        .include(manifest.join("cpp"))
        .include(&dir);
    for d in M4_INCLUDE_DIRS {
        build.include(src.join(d));
    }
    build
        .include(src.join(SDK_INCLUDE_DIR))
        .define("SDK_FROM_TOOL", None)
        // The game's Lua is built with this (tm_prefix.h); lua.h's declarations depend on it.
        .define("LUA_NUMBER", "int");
    for file in M4_GLUE_SOURCES {
        build.file(manifest.join(file));
    }
    build.warnings(false);
    let compiler = build.get_compiler();
    if compiler.is_like_msvc() {
        // Not /EHsc, which lets the compiler assume that C-linkage functions never throw: the glue's ScriptLoader::load
        // does, through the game's (test `a_missing_script_stops_the_game_code`).
        build
            .flag("/EHs")
            .flag("/bigobj")
            .define("_CRT_SECURE_NO_WARNINGS", None)
            .define("NOMINMAX", None);
    } else {
        // The game's build: -char signed. Signed overflow wraps on the DS; the game reads vectors through casts;
        // it takes the address of temporaries, which GCC allows only with -fpermissive.
        build
            .flag("-fsigned-char")
            .flag("-fwrapv")
            .flag("-fno-strict-aliasing")
            .flag_if_supported("-fpermissive");
    }
    build.compile("tmds_oracle_m4");
}

/// Builds the M5 reference (cars) into the static library `tmds_oracle_m5` (C++): the extracts of [`m5_extracts`] cut
/// into `$OUT_DIR/m5/`, those of [`m4_extracts`] it shares (cut again by [`build_m4`], from the same text), the files of
/// [`M5_WHOLE_FILES`] included from the checkout, and our glue, in the namespaces `tmds_m5*` (`shim/cars/cars_rename.h`
/// renames the C-linkage names). Compiler settings as for M4. Nothing is written into this repository.
fn build_m5(src: &Path, manifest: &Path, out_dir: &Path) {
    let extracts = m5_extracts();
    let shared = m4_extracts();
    let missing: Vec<PathBuf> = extracts
        .iter()
        .chain(&shared)
        .map(|e| e.file)
        .chain(M5_WHOLE_FILES.iter().copied())
        .map(|p| src.join(p))
        .chain([src.join(SDK_INCLUDE_DIR)])
        .filter(|p| !p.exists())
        .collect();
    assert!(
        missing.is_empty(),
        "TMDS_DECOMP_DIR is set but these M5 paths are missing: {}",
        missing
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    );
    for file in M5_WHOLE_FILES {
        println!("cargo::rerun-if-changed={}", src.join(file).display());
    }
    let (dir, shared_dir) = (out_dir.join("m5"), out_dir.join("m4"));
    for (extracts, dir) in [(&extracts, &dir), (&shared, &shared_dir)] {
        std::fs::create_dir_all(dir).unwrap_or_else(|e| panic!("creating {}: {e}", dir.display()));
        write_extracts(extracts, src, dir);
    }

    let mut build = cc::Build::new();
    build
        .cpp(true)
        .include(manifest.join("shim/cars"))
        .include(manifest.join("shim/tracks"))
        .include(manifest.join("shim/g3d"))
        .include(manifest.join("shim"))
        .include(manifest.join("cpp"))
        .include(&dir)
        .include(&shared_dir);
    for d in M5_INCLUDE_DIRS {
        build.include(src.join(d));
    }
    build
        .include(src.join(SDK_INCLUDE_DIR))
        .define("SDK_FROM_TOOL", None)
        .define("LUA_NUMBER", "int");
    for file in M5_GLUE_SOURCES {
        build.file(manifest.join(file));
    }
    build.warnings(false);
    if build.get_compiler().is_like_msvc() {
        build
            .flag("/EHs")
            .flag("/bigobj")
            .define("_CRT_SECURE_NO_WARNINGS", None)
            .define("NOMINMAX", None);
    } else {
        build
            .flag("-fsigned-char")
            .flag("-fwrapv")
            .flag("-fno-strict-aliasing")
            .flag_if_supported("-fpermissive");
    }
    build.compile("tmds_oracle_m5");
}

/// Builds the M6 reference (a race driven by a ghost) into the static library `tmds_oracle_m6` (C++): the extracts of
/// [`m6_extracts`] cut into `$OUT_DIR/m6/`, those of [`m5_extracts`] and [`m4_extracts`] its fixed-point library shares, the files
/// of [`M6_WHOLE_FILES`] included from the checkout, and our glue, in the namespaces `tmds_m6*`. Include order: the ghosts' stand-ins
/// (`shim/ghosts`) first, then as for M5; compiler settings as for M4. Nothing is written into this repository.
fn build_m6(src: &Path, manifest: &Path, out_dir: &Path) {
    let sets = [
        (m6_extracts(), "m6"),
        (m5_extracts(), "m5"),
        (m4_extracts(), "m4"),
    ];
    let missing: Vec<PathBuf> = sets
        .iter()
        .flat_map(|(extracts, _)| extracts.iter().map(|e| e.file))
        .chain(M6_WHOLE_FILES.iter().copied())
        .map(|p| src.join(p))
        .filter(|p| !p.exists())
        .collect();
    assert!(
        missing.is_empty(),
        "TMDS_DECOMP_DIR is set but these M6 paths are missing: {}",
        missing
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    );
    for file in M6_WHOLE_FILES {
        println!("cargo::rerun-if-changed={}", src.join(file).display());
    }
    let mut build = cc::Build::new();
    build
        .cpp(true)
        .include(manifest.join("shim/ghosts"))
        .include(manifest.join("shim/cars"))
        .include(manifest.join("shim/tracks"))
        .include(manifest.join("shim/g3d"))
        .include(manifest.join("shim"))
        .include(manifest.join("cpp"));
    for (extracts, name) in &sets {
        let dir = out_dir.join(name);
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("creating {}: {e}", dir.display()));
        write_extracts(extracts, src, &dir);
        build.include(dir);
    }
    for d in M5_INCLUDE_DIRS {
        build.include(src.join(d));
    }
    build
        .include(src.join(SDK_INCLUDE_DIR))
        .define("SDK_FROM_TOOL", None);
    for file in M6_GLUE_SOURCES {
        build.file(manifest.join(file));
    }
    build.warnings(false);
    if build.get_compiler().is_like_msvc() {
        build
            .flag("/EHs")
            .flag("/bigobj")
            .define("_CRT_SECURE_NO_WARNINGS", None)
            .define("NOMINMAX", None);
    } else {
        build
            .flag("-fsigned-char")
            .flag("-fwrapv")
            .flag("-fno-strict-aliasing")
            .flag_if_supported("-fpermissive");
    }
    build.compile("tmds_oracle_m6");
}

/// Builds the M7 reference (texts, pictures, sounds) into the static library `tmds_oracle_m7` (C++): the extracts of
/// [`m7_extracts`] cut into `$OUT_DIR/m7/`, those of [`m4_extracts`] and [`m5_extracts`] it shares (the fixed-point library,
/// `LuaRef`), the files of [`M7_WHOLE_FILES`] included from the checkout, and our glue, in the namespaces `tmds_m7*`. Include
/// order: our 2D and sound shims (`shim/ui`) first, then as for M5; compiler settings as for M4. Nothing is written into this
/// repository.
fn build_m7(src: &Path, manifest: &Path, out_dir: &Path) {
    let sets = [
        (m7_extracts(), "m7"),
        (m5_extracts(), "m5"),
        (m4_extracts(), "m4"),
    ];
    let missing: Vec<PathBuf> = sets
        .iter()
        .flat_map(|(extracts, _)| extracts.iter().map(|e| e.file))
        .chain(M7_WHOLE_FILES.iter().copied())
        .map(|p| src.join(p))
        .filter(|p| !p.exists())
        .collect();
    assert!(
        missing.is_empty(),
        "TMDS_DECOMP_DIR is set but these M7 paths are missing: {}",
        missing
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    );
    for file in M7_WHOLE_FILES {
        println!("cargo::rerun-if-changed={}", src.join(file).display());
    }
    let mut build = cc::Build::new();
    build.cpp(true);
    for shim in [
        "shim/ui",
        "shim/cars",
        "shim/tracks",
        "shim/g3d",
        "shim",
        "cpp",
    ] {
        build.include(manifest.join(shim));
    }
    for (extracts, name) in &sets {
        let dir = out_dir.join(name);
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("creating {}: {e}", dir.display()));
        write_extracts(extracts, src, &dir);
        build.include(dir);
    }
    for d in M7_INCLUDE_DIRS {
        build.include(src.join(d));
    }
    build
        .include(src.join(SDK_INCLUDE_DIR))
        .define("SDK_FROM_TOOL", None)
        .define("LUA_NUMBER", "int");
    for file in M7_GLUE_SOURCES {
        build.file(manifest.join(file));
    }
    build.warnings(false);
    if build.get_compiler().is_like_msvc() {
        build
            .flag("/EHs")
            .flag("/bigobj")
            .define("_CRT_SECURE_NO_WARNINGS", None)
            .define("NOMINMAX", None);
    } else {
        build
            .flag("-fsigned-char")
            .flag("-fwrapv")
            .flag("-fno-strict-aliasing")
            .flag_if_supported("-fpermissive");
    }
    build.compile("tmds_oracle_m7");
}

/// Builds the M8 reference (saves) into the static library `tmds_oracle_m8` (C++): the extracts of [`m8_extracts`] cut into
/// `$OUT_DIR/m8/`, the files of [`M8_WHOLE_FILES`] included from the checkout, and our glue, in the namespace `tmds_m8`. No SDK
/// header is used. Nothing is written into this repository.
fn build_m8(src: &Path, manifest: &Path, out_dir: &Path) {
    let extracts = m8_extracts();
    let missing: Vec<String> = extracts
        .iter()
        .map(|e| e.file)
        .chain(M8_WHOLE_FILES.iter().copied())
        .filter(|p| !src.join(p).exists())
        .map(|p| src.join(p).display().to_string())
        .collect();
    assert!(
        missing.is_empty(),
        "TMDS_DECOMP_DIR is set but these M8 paths are missing: {}",
        missing.join(", ")
    );
    for file in M8_WHOLE_FILES {
        println!("cargo::rerun-if-changed={}", src.join(file).display());
    }
    let dir = out_dir.join("m8");
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("creating {}: {e}", dir.display()));
    write_extracts(&extracts, src, &dir);
    let mut build = cc::Build::new();
    build.cpp(true);
    for shim in ["shim/saves", "shim/g3d", "shim", "cpp"] {
        build.include(manifest.join(shim));
    }
    build.include(&dir).include(src.join("io")).include(src);
    for file in M8_GLUE_SOURCES {
        build.file(manifest.join(file));
    }
    build.warnings(false);
    if build.get_compiler().is_like_msvc() {
        build
            .flag("/EHs")
            .define("_CRT_SECURE_NO_WARNINGS", None)
            .define("NOMINMAX", None);
    } else {
        build
            .flag("-fsigned-char")
            .flag("-fwrapv")
            .flag("-fno-strict-aliasing")
            .flag_if_supported("-fpermissive");
    }
    build.compile("tmds_oracle_m8");
}

/// Cuts every extract out of its game source into `dir`, with its host transformations applied (see [`M3Extract`]).
fn write_extracts(extracts: &[M3Extract], src: &Path, dir: &Path) {
    let line_path = |path: &Path| {
        path.display()
            .to_string()
            .replace('\\', "/")
            .replace('"', "\\\"")
    };
    for e in extracts {
        let path = src.join(e.file);
        println!("cargo::rerun-if-changed={}", path.display());
        let text = read_latin1(&path);
        let mut items: Vec<(usize, String)> = Vec::new();
        for cut in &e.cuts {
            match cut {
                Cut::One(prefix) => {
                    let item = extract_item(&text, prefix).unwrap_or_else(|why| {
                        panic!(
                            "{}: cutting the item starting with {prefix:?}: {why}; the extraction needs updating for \
                             this checkout",
                            path.display()
                        )
                    });
                    items.push((item.line, item.body.to_owned()));
                }
                Cut::Macro(prefix) => {
                    let lines: Vec<&str> = text.lines().collect();
                    let at: Vec<usize> = (0..lines.len())
                        .filter(|&i| lines[i].starts_with(prefix))
                        .collect();
                    let [first] = at[..] else {
                        panic!(
                            "{}: {} lines start with {prefix:?}, expected one macro",
                            path.display(),
                            at.len()
                        );
                    };
                    let more = lines[first..]
                        .iter()
                        .take_while(|l| l.trim_end().ends_with('\\'))
                        .count();
                    items.push((first + 1, lines[first..=first + more].join("\n")));
                }
                Cut::Function(name) => {
                    let found = definitions(&text, name);
                    let [(at, _, close)] = found[..] else {
                        panic!(
                            "{}: {} definitions of {name}; the extraction needs updating for this checkout",
                            path.display(),
                            found.len()
                        );
                    };
                    let start = text[..at].rfind('\n').map_or(0, |k| k + 1);
                    let open = close + text[close..].find('{').unwrap_or(0);
                    let end = past_closing(&text, open)
                        .unwrap_or_else(|| panic!("{}: {name} has no end", path.display()));
                    let line = text[..start].matches('\n').count() + 1;
                    items.push((line, text[start..end].to_owned()));
                }
                Cut::Typedef { name, field } => {
                    let found: Vec<(usize, usize)> = typedefs(&text, name)
                        .into_iter()
                        .filter(|&(a, b)| field.is_none_or(|(ty, m)| has_field(&text[a..b], ty, m)))
                        .collect();
                    let [(start, end)] = found[..] else {
                        panic!(
                            "{}: {} typedefs of {name}; the extraction needs updating for this checkout",
                            path.display(),
                            found.len()
                        );
                    };
                    let line = text[..start].matches('\n').count() + 1;
                    items.push((line, text[start..end].to_owned()));
                }
                Cut::Whole => items.push((1, text.clone())),
                Cut::EveryLine(prefix, count) => {
                    let lines: Vec<(usize, String)> = text
                        .lines()
                        .enumerate()
                        .filter(|(_, l)| l.trim_start().starts_with(prefix))
                        .map(|(i, l)| (i + 1, l.trim_start().to_owned()))
                        .collect();
                    assert_eq!(
                        lines.len(),
                        *count,
                        "{}: expected {count} lines starting with {prefix:?}",
                        path.display()
                    );
                    items.extend(lines);
                }
            }
        }
        for (edit, why) in &e.edits {
            let mut applied = 0;
            for (_, body) in &mut items {
                let edited = edit.apply(body).unwrap_or_else(|e| {
                    panic!(
                        "{}: host transformation ({why}): {e}; it needs updating for this checkout",
                        path.display()
                    )
                });
                if let Some(new) = edited {
                    assert_eq!(
                        new.lines().count(),
                        body.lines().count(),
                        "a host transformation ({why}) must keep the line count"
                    );
                    *body = new;
                    applied += 1;
                }
            }
            assert_eq!(
                applied,
                1,
                "{}: a host transformation ({why}) must apply to exactly one item of the extract",
                path.display()
            );
        }
        let mut generated = String::new();
        for (line, body) in &items {
            generated.push_str(&format!("#line {line} \"{}\"\n{body}\n", line_path(&path)));
        }
        write_latin1(&dir.join(e.include), &generated);
    }
}

/// The byte offsets where `text` holds `token` as a whole identifier or number.
fn token_offsets(text: &str, token: &str) -> Vec<usize> {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
    text.match_indices(token)
        .map(|(i, _)| i)
        .filter(|&i| {
            !word(text[..i].chars().next_back()) && !word(text[i + token.len()..].chars().next())
        })
        .collect()
}

/// `text` with every whole token `from` replaced, and how many there were.
fn replace_token(text: &str, from: &str, to: &str) -> (String, usize) {
    let at = token_offsets(text, from);
    let mut out = text.to_owned();
    for &i in at.iter().rev() {
        out.replace_range(i..i + from.len(), to);
    }
    (out, at.len())
}

/// Every `typedef struct|union|enum [tag] { .. } name;` in `text`: from the keyword to past the semicolon.
fn typedefs(text: &str, name: &str) -> Vec<(usize, usize)> {
    token_offsets(text, "typedef")
        .into_iter()
        .filter_map(|start| {
            let open = start + text[start..].find(['{', ';'])?;
            if !text[open..].starts_with('{') {
                return None;
            }
            let end = past_closing(text, open)?;
            let semicolon = end + text[end..].find(';')?;
            (text[end..semicolon].trim() == name).then_some((start, semicolon + 1))
        })
        .collect()
}

/// Whether a line of `text` starts with the type `ty`, then the member `name`.
fn has_field(text: &str, ty: &str, name: &str) -> bool {
    text.lines().any(|l| {
        let rest = l.trim_start().strip_prefix(ty);
        rest.is_some_and(|r| {
            r.starts_with(char::is_whitespace)
                && token_offsets(r, name).first() == Some(&(r.len() - r.trim_start().len()))
        })
    })
}

/// The offset just past the bracket that closes the one at `open` (`(`, `[` or `{`), counting that kind only.
fn past_closing(text: &str, open: usize) -> Option<usize> {
    let (o, c) = match text.as_bytes().get(open)? {
        b'(' => ('(', ')'),
        b'[' => ('[', ']'),
        b'{' => ('{', '}'),
        _ => return None,
    };
    let mut depth = 0usize;
    for (i, ch) in text[open..].char_indices() {
        if ch == o {
            depth += 1;
        } else if ch == c {
            depth -= 1;
            if depth == 0 {
                return Some(open + i + 1);
            }
        }
    }
    None
}

impl Edit {
    /// The edited item; `None` when what the edit names does not occur in it; an error when it occurs, but not as the edit
    /// says. Mechanical, on the text (comments are not special-cased): a wrong edit fails to compile.
    fn apply(&self, text: &str) -> Result<Option<String>, String> {
        let splice = |a: usize, b: usize, new: &str| format!("{}{new}{}", &text[..a], &text[b..]);
        match *self {
            Edit::InList {
                name,
                from,
                to,
                count,
            } => {
                let at: Vec<usize> = token_offsets(text, name)
                    .into_iter()
                    .map(|i| i + name.len())
                    .filter(|&i| text[i..].starts_with('('))
                    .collect();
                let [open] = at[..] else {
                    return if at.is_empty() {
                        Ok(None)
                    } else {
                        Err(format!("{} lists after {name}", at.len()))
                    };
                };
                let end = past_closing(text, open).ok_or("unbalanced '('")?;
                let (list, n) = replace_token(&text[open..end], from, to);
                if n != count {
                    return Err(format!(
                        "{n} times {from} in the list after {name}, not {count}"
                    ));
                }
                Ok(Some(splice(open, end, &list)))
            }
            Edit::Parameter {
                function,
                parameter,
                from,
                to,
            } => {
                let lists: Vec<usize> = token_offsets(text, function)
                    .into_iter()
                    .filter(|&i| !text[..i].ends_with('~'))
                    .map(|i| i + function.len())
                    .filter(|&i| text[i..].starts_with('('))
                    .collect();
                let [open] = lists[..] else {
                    return if lists.is_empty() {
                        Ok(None)
                    } else {
                        Err(format!("{} lists after {function}", lists.len()))
                    };
                };
                let end = past_closing(text, open).ok_or("unbalanced '('")?;
                let at: Vec<usize> = token_offsets(&text[open..end], parameter)
                    .into_iter()
                    .filter_map(|i| {
                        let before = text[open..open + i].trim_end();
                        let start = before.len().checked_sub(from.len())?;
                        token_offsets(before, from)
                            .contains(&start)
                            .then_some(open + start)
                    })
                    .collect();
                let [start] = at[..] else {
                    return Err(format!(
                        "{} parameters {from} {parameter} of {function}",
                        at.len()
                    ));
                };
                Ok(Some(splice(start, start + from.len(), to)))
            }
            Edit::Cast {
                before,
                from,
                to,
                count,
            } => {
                let cast = format!("({from})");
                let at: Vec<usize> = token_offsets(text, before)
                    .into_iter()
                    .filter(|&i| text[..i].ends_with(&cast))
                    .map(|i| i - cast.len())
                    .collect();
                if at.is_empty() {
                    return Ok(None);
                }
                if at.len() != count {
                    return Err(format!(
                        "{} casts {cast} before {before}, not {count}",
                        at.len()
                    ));
                }
                let mut out = text.to_owned();
                for &i in at.iter().rev() {
                    out.replace_range(i..i + cast.len(), &format!("({to})"));
                }
                Ok(Some(out))
            }
            Edit::Local { name, from, to } => {
                let statements: Vec<(usize, usize)> = token_offsets(text, name)
                    .into_iter()
                    .filter_map(|i| {
                        let start = text[..i].rfind([';', '{', '}']).map_or(0, |k| k + 1);
                        let end = i + text[i..].find(';')?;
                        let after = text[i + name.len()..].trim_start();
                        let declares = after.starts_with(';')
                            || (after.starts_with('=') && !after.starts_with("=="));
                        (declares && !token_offsets(&text[start..i], from).is_empty())
                            .then_some((start, end))
                    })
                    .collect();
                match statements[..] {
                    [] => Ok(None),
                    [(a, b)] => Ok(Some(splice(a, b, &replace_token(&text[a..b], from, to).0))),
                    _ => Err(format!("{} declarations of {name}", statements.len())),
                }
            }
            Edit::VariableLengthArray { name } => {
                let start = format!("char {name}[");
                let at = token_offsets(text, "char")
                    .into_iter()
                    .filter(|&i| text[i..].starts_with(&start))
                    .collect::<Vec<_>>();
                let [i] = at[..] else {
                    return if at.is_empty() {
                        Ok(None)
                    } else {
                        Err(format!("{} arrays {name}", at.len()))
                    };
                };
                let open = i + start.len() - 1;
                let end = past_closing(text, open).ok_or("unbalanced '['")?;
                let size = &text[open + 1..end - 1];
                Ok(Some(splice(
                    i,
                    end,
                    &format!(
                        "std::vector<char> tmds_{name}({size}); char* {name} = &tmds_{name}[0]"
                    ),
                )))
            }
            Edit::Indexing {
                function,
                member,
                index,
                with,
                count,
            } => {
                let found = definitions(text, function);
                let [(_, _, close)] = found[..] else {
                    return if found.is_empty() {
                        Ok(None)
                    } else {
                        Err(format!("{} definitions of {function}", found.len()))
                    };
                };
                let open = close + text[close..].find('{').ok_or("no body")?;
                let end = past_closing(text, open).ok_or("unbalanced '{'")?;
                let mut out = text.to_owned();
                let mut n = 0;
                // From the last to the first, so that the offsets before stay right.
                for i in token_offsets(text, member).into_iter().rev() {
                    if i < open || i >= end || !text[..i].ends_with("->") {
                        continue;
                    }
                    let object_end = i - 2;
                    let object = text[..object_end]
                        .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                        .map_or(0, |k| k + 1);
                    let mut args = vec![&text[object..object_end]];
                    let mut at = i + member.len();
                    while text[at..].starts_with('[') {
                        let stop = past_closing(text, at).ok_or("unbalanced '['")?;
                        args.push(&text[at + 1..stop - 1]);
                        at = stop;
                    }
                    if args.len() < 2 || index.is_some_and(|x| args[1] != x) {
                        continue;
                    }
                    out.replace_range(object..at, &format!("{with}({})", args.join(", ")));
                    n += 1;
                }
                if n != count {
                    return Err(format!("{n} times {member}[..] in {function}, not {count}"));
                }
                Ok(Some(out))
            }
            Edit::AddMember { name, member } => {
                let head = format!("struct {name} {{");
                match text.match_indices(&head).collect::<Vec<_>>()[..] {
                    [] => Ok(None),
                    [(i, _)] => {
                        let at = i + head.len();
                        Ok(Some(splice(
                            at,
                            at,
                            &format!(" {member}  /* tmds-oracle */"),
                        )))
                    }
                    _ => Err(format!("several struct {name}")),
                }
            }
            Edit::Token { from, to, count } => match replace_token(text, from, to) {
                (_, 0) => Ok(None),
                (new, n) if n == count => Ok(Some(new)),
                (_, n) => Err(format!("{n} times {from}, not {count}")),
            },
            Edit::AssignedCast { member, from, to } => {
                let cast = format!("({from})");
                let at: Vec<usize> = token_offsets(text, member)
                    .into_iter()
                    .filter_map(|i| {
                        let after = i + member.len();
                        let value = text[after..].trim_start().strip_prefix('=')?.trim_start();
                        value.starts_with(&cast).then(|| text.len() - value.len())
                    })
                    .collect();
                match at[..] {
                    [] => Ok(None),
                    [i] => Ok(Some(splice(i, i + cast.len(), &format!("({to})")))),
                    _ => Err(format!("{} casts of what {member} is set to", at.len())),
                }
            }
            Edit::DropForward { name } => {
                let declaration = format!("struct {name};");
                match text.match_indices(&declaration).collect::<Vec<_>>()[..] {
                    [] => Ok(None),
                    [(i, _)] => {
                        let line = text[..i].rfind('\n').map_or(0, |k| k + 1);
                        let before = text[..line].trim_end();
                        let last = before.rfind('\n').map_or(0, |k| k + 1);
                        let (start, breaks) = if before[last..].starts_with("template") {
                            (last, "\n")
                        } else {
                            (i, "")
                        };
                        Ok(Some(splice(
                            start,
                            i + declaration.len(),
                            &format!("/* tmds-oracle: {name} dropped */{breaks}"),
                        )))
                    }
                    _ => Err(format!("several declarations of {name}")),
                }
            }
        }
    }
}

/// The item of `text` whose first line starts (after indentation) with `prefix`, cut mechanically: from the start
/// of that line to the `;` that ends it when one comes, outside parentheses, before any `{` (a declaration), else to
/// the `}` that balances its first `{`, plus a `;` right after it (a struct or an initialised array). Exactly one
/// line may match. Braces and semicolons inside strings or comments are not special-cased: a wrong cut fails to
/// compile, loudly, and cannot silently change the code.
fn extract_item<'a>(text: &'a str, prefix: &str) -> Result<Extract<'a>, String> {
    let mut matches = Vec::new();
    let mut offset = 0;
    for (i, line) in text.split_inclusive('\n').enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with(prefix) {
            matches.push((i + 1, offset + (line.len() - trimmed.len())));
        }
        offset += line.len();
    }
    let [(line, start)] = matches[..] else {
        return Err(format!("{} lines match", matches.len()));
    };
    let rest = &text[start..];
    let (mut braces, mut parens) = (0usize, 0usize);
    let mut opened = false;
    for (i, c) in rest.char_indices() {
        match c {
            '(' => parens += 1,
            ')' => parens = parens.saturating_sub(1),
            ';' if !opened && parens == 0 => {
                return Ok(Extract {
                    line,
                    body: &rest[..=i],
                });
            }
            '{' => {
                braces += 1;
                opened = true;
            }
            '}' => {
                braces = braces.checked_sub(1).ok_or("unbalanced '}'")?;
                if braces == 0 {
                    let end = if rest[i + 1..].starts_with(';') {
                        i + 1
                    } else {
                        i
                    };
                    return Ok(Extract {
                        line,
                        body: &rest[..=end],
                    });
                }
            }
            _ => {}
        }
    }
    Err("no end found".into())
}

/// Builds the game's patched Lua 5.0.2 (`$TMDS_DECOMP_DIR/src/vendor/lua`) for the host, as C, into the static
/// library `tmds_oracle_lua`.
///
/// Every Lua file used (the sources in [`LUA_ROM_SOURCES`] and [`LUA_LINK_ONLY_SOURCES`], every header in
/// [`LUA_HEADER_DIRS`], and the prefix) is mirrored into `$OUT_DIR/lua/` with a `#line` pointing back at the
/// game's file, and [`LUA_TRANSFORMS`] applied there. The whole tree is mirrored, not only the transformed files,
/// because a `"..."` include is looked up next to the including file first: a game `.c` compiled in place would
/// pick up the untransformed `llimits.h` beside it. Nothing is written into this repository.
fn build_lua(src: &Path, manifest: &Path, out_dir: &Path) {
    let lua = src.join(LUA_DIR);
    let mirror = out_dir.join("lua");
    let mut files: Vec<String> = LUA_ROM_SOURCES
        .iter()
        .chain(LUA_LINK_ONLY_SOURCES)
        .map(|s| (*s).to_owned())
        .collect();
    files.push(LUA_PREFIX.to_owned());
    for dir in LUA_HEADER_DIRS {
        let entries = std::fs::read_dir(lua.join(dir)).unwrap_or_else(|e| {
            panic!(
                "TMDS_DECOMP_DIR is set but {} is unreadable: {e}",
                lua.join(dir).display()
            )
        });
        let mut headers: Vec<String> = entries
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".h"))
            .map(|n| format!("{dir}/{n}"))
            .collect();
        headers.sort();
        files.extend(headers);
    }
    let missing: Vec<String> = files
        .iter()
        .filter(|f| !lua.join(f).is_file())
        .cloned()
        .collect();
    assert!(
        missing.is_empty(),
        "TMDS_DECOMP_DIR is set but these Lua files are missing under {}: {}",
        lua.display(),
        missing.join(", ")
    );

    let mut used = vec![0usize; LUA_TRANSFORMS.len()];
    for file in &files {
        let path = lua.join(file);
        println!("cargo::rerun-if-changed={}", path.display());
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("reading {}: {e}", path.display()))
            .replace("\r\n", "\n");
        let mut text = text;
        for (i, (target, from, to, why)) in LUA_TRANSFORMS.iter().enumerate() {
            if *target != file.as_str() {
                continue;
            }
            assert_eq!(
                from.lines().count(),
                to.lines().count(),
                "transform of {target} ({why}) must keep the line count"
            );
            let count = text.matches(from).count();
            assert!(
                count == 1,
                "{}: expected the text {from:?} exactly once (found {count}); the host transformation ({why}) \
                 needs updating for this checkout",
                path.display()
            );
            text = text.replacen(from, to, 1);
            used[i] += 1;
        }
        let generated = format!(
            "#line 1 \"{}\"\n{text}",
            path.display()
                .to_string()
                .replace('\\', "/")
                .replace('"', "\\\"")
        );
        let dest = mirror.join(file);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)
                .unwrap_or_else(|e| panic!("creating {}: {e}", parent.display()));
        }
        std::fs::write(&dest, generated)
            .unwrap_or_else(|e| panic!("writing {}: {e}", dest.display()));
    }
    for (i, (target, _, _, why)) in LUA_TRANSFORMS.iter().enumerate() {
        assert!(
            used[i] == 1,
            "transform of {target} ({why}) was not applied"
        );
    }

    // FX_SinCosTable_: computed here (see write_sin_cos_table), checked against the ROM's table by a test.
    write_sin_cos_table(&out_dir.join("fx_sin_cos_table.inc"));

    let mut build = cc::Build::new();
    build.cpp(false);
    for dir in LUA_HEADER_DIRS {
        build.include(mirror.join(dir));
    }
    build.include(&mirror).include(out_dir);
    for file in LUA_ROM_SOURCES.iter().chain(LUA_LINK_ONLY_SOURCES) {
        build.file(mirror.join(file));
    }
    for file in LUA_GLUE_SOURCES {
        build.file(manifest.join(file));
    }
    let prefix = mirror.join(LUA_PREFIX);
    build.warnings(false);
    let compiler = build.get_compiler();
    if compiler.is_like_msvc() {
        build
            .flag(format!("/FI{}", prefix.display()))
            // lmathlib.c uses C99 `static inline`; MSVC's C needs /std:c11 for `inline`.
            .flag("/std:c11")
            .define("_CRT_SECURE_NO_WARNINGS", None);
    } else {
        build
            .flag("-include")
            .flag(prefix.display().to_string())
            // The game's build: -char signed (Makefile CFLAGS).
            .flag("-fsigned-char")
            // Signed overflow wraps on the DS (ARM add/shift); keep that rather than let the optimizer assume
            // it cannot happen (lvm.c ADD/SUB/UNM on raw fx32 ints, lobject.h fb2int).
            .flag("-fwrapv");
    }
    build.compile("tmds_oracle_lua");
}

/// Writes NitroSDK's `FX_SinCosTable_` as a C initializer: 4096 pairs `{sin, cos}` of the angle `i * 2π / 4096`,
/// as fx16 (4.12) rounded to nearest. Ours, computed; the test `fx_sin_cos_table_matches_rom` compares it with the
/// table in the ROM (ARM9 `0x020d438c`, `dsd-config/arm9/symbols.txt`).
fn write_sin_cos_table(path: &Path) {
    let mut text = String::from("/* generated by build.rs (write_sin_cos_table) */\n");
    for i in 0..4096u32 {
        let angle = f64::from(i) * std::f64::consts::TAU / 4096.0;
        let sin = (angle.sin() * 4096.0).round() as i16;
        let cos = (angle.cos() * 4096.0).round() as i16;
        text.push_str(&format!("{sin}, {cos},\n"));
    }
    std::fs::write(path, text).unwrap_or_else(|e| panic!("writing {}: {e}", path.display()));
}

/// A function definition cut out of a source file: its text and the 1-based line it starts on.
struct Extract<'a> {
    line: usize,
    body: &'a str,
}

/// The definition whose first line (trimmed) is `first_line`, up to the `}` that balances its first `{`.
/// `None` unless exactly one line matches: a second match (another overload, a copy under `#if 0` or in a
/// comment) makes the choice ambiguous, so the build stops rather than guess.
/// Mechanical only: braces inside strings or comments are not special-cased, so a definition with such braces
/// would be cut wrongly and fail to compile (loudly), never silently change.
fn extract_definition<'a>(text: &'a str, first_line: &str) -> Option<Extract<'a>> {
    let mut matches = Vec::new();
    let mut offset = 0;
    for (i, line) in text.split_inclusive('\n').enumerate() {
        if line.trim() == first_line {
            matches.push((i + 1, offset));
        }
        offset += line.len();
    }
    let [(line, start)] = matches[..] else {
        return None;
    };
    let rest = text.get(start..)?;
    let mut depth = 0usize;
    for (i, c) in rest.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(Extract {
                        line,
                        body: rest.get(..=i)?,
                    });
                }
            }
            _ => {}
        }
    }
    None
}

/// A source file as text, one char per byte (Latin-1) and LF line ends: NitroSystem sources are not UTF-8
/// (Shift-JIS comments), and [`write_latin1`] writes such text back byte for byte.
fn read_latin1(path: &Path) -> String {
    std::fs::read(path)
        .unwrap_or_else(|e| panic!("reading {}: {e}", path.display()))
        .iter()
        .map(|&b| char::from(b))
        .collect::<String>()
        .replace("\r\n", "\n")
}

/// Writes text from [`read_latin1`] (plus ASCII of ours) back as bytes.
fn write_latin1(path: &Path, text: &str) {
    let bytes: Vec<u8> = text
        .chars()
        .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
        .collect();
    std::fs::write(path, bytes).unwrap_or_else(|e| panic!("writing {}: {e}", path.display()));
}

/// Every definition of the C function `name` in `text`: `(offset of the name, offset of its "(", offset of the
/// matching ")")` where `name(` starts an identifier and the parameter list is followed, after whitespace, by
/// `{`. Declarations (`;`) and calls are not definitions. Mechanical: identifiers only, no copied source text.
fn definitions(text: &str, name: &str) -> Vec<(usize, usize, usize)> {
    let bytes = text.as_bytes();
    let pattern = format!("{name}(");
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(k) = text.get(from..).and_then(|t| t.find(&pattern)) {
        let at = from + k;
        from = at + 1;
        if at > 0 && (bytes[at - 1].is_ascii_alphanumeric() || bytes[at - 1] == b'_') {
            continue;
        }
        let open = at + name.len();
        let mut depth = 0usize;
        let mut close = None;
        for (i, &c) in bytes[open..].iter().enumerate() {
            match c {
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(open + i);
                        break;
                    }
                }
                b';' | b'{' | b'}' => break,
                _ => {}
            }
        }
        let Some(close) = close else { continue };
        if text[close + 1..].trim_start().starts_with('{') {
            out.push((at, open, close));
        }
    }
    out
}

/// A definition written NitroSystem-style, located by identifiers only: exactly one definition of `name` (see
/// [`definitions`]) whose name starts its line and whose line before is just the return type `ret`. The cut runs
/// from the return-type line to the `}` that balances the first `{` after it. Mechanical, as
/// [`extract_definition`].
fn extract_named_definition<'a>(text: &'a str, ret: &str, name: &str) -> Option<Extract<'a>> {
    let candidates: Vec<usize> = definitions(text, name)
        .into_iter()
        .filter_map(|(at, _, _)| {
            let line_start = text[..at].rfind('\n').map_or(0, |i| i + 1);
            if !text[line_start..at].trim().is_empty() || line_start == 0 {
                return None;
            }
            let prev_start = text[..line_start - 1].rfind('\n').map_or(0, |i| i + 1);
            (text[prev_start..line_start - 1].trim() == ret).then_some(prev_start)
        })
        .collect();
    let [start] = candidates[..] else {
        return None;
    };
    let line = text[..start].matches('\n').count() + 1;
    let rest = text.get(start..)?;
    let mut depth = 0usize;
    for (k, c) in rest.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(Extract {
                        line,
                        body: rest.get(..=k)?,
                    });
                }
            }
            _ => {}
        }
    }
    None
}

/// `text` with ` tmds_unused` inserted after the one unnamed parameter of `function` whose code (comments removed)
/// is exactly the type tokens `ty`. `None` unless `function` has exactly one definition (see [`definitions`]) and
/// exactly one parameter matches. Inserted on the parameter's own line, before any comment there.
fn name_unnamed_parameter(text: &str, function: &str, ty: &str) -> Option<String> {
    let [(_, open, close)] = definitions(text, function)[..] else {
        return None;
    };
    let tokens = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let want = tokens(ty);
    // Top-level parameters as byte ranges of `text`.
    let mut params = Vec::new();
    let (mut depth, mut start) = (0usize, open + 1);
    for (i, &c) in text.as_bytes()[open + 1..close].iter().enumerate() {
        match c {
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                params.push((start, open + 1 + i));
                start = open + 2 + i;
            }
            _ => {}
        }
    }
    params.push((start, close));
    let strip_comments = |s: &str| -> String {
        let mut out = String::new();
        let mut rest = s;
        loop {
            match (rest.find("//"), rest.find("/*")) {
                (Some(a), b) if b.is_none_or(|b| a < b) => {
                    out.push_str(&rest[..a]);
                    rest = rest[a..].find('\n').map_or("", |n| &rest[a + n..]);
                }
                (_, Some(b)) => {
                    out.push_str(&rest[..b]);
                    rest = rest[b + 2..]
                        .find("*/")
                        .map_or("", |e| &rest[b + 2 + e + 2..]);
                }
                _ => {
                    out.push_str(rest);
                    return out;
                }
            }
        }
    };
    let matching: Vec<(usize, usize)> = params
        .into_iter()
        .filter(|&(s, e)| tokens(&strip_comments(&text[s..e])) == want)
        .collect();
    let [(s, e)] = matching[..] else {
        return None;
    };
    let segment = &text[s..e];
    let code_end = [segment.find("//"), segment.find("/*")]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(segment.len());
    let insert = s + segment[..code_end].trim_end().len();
    Some(format!(
        "{} tmds_unused{}",
        &text[..insert],
        &text[insert..]
    ))
}

/// Host ABI settings that keep the game code's behaviour (see docs/oracle.md, "Host ABI").
fn configure_compiler(build: &mut cc::Build) {
    let compiler = build.get_compiler();
    if compiler.is_like_msvc() {
        // <vector> needs C++ exceptions enabled; strcpy/sscanf are fine for this code.
        build.flag("/EHsc").define("_CRT_SECURE_NO_WARNINGS", None);
        // MSVC's char is signed, as the game's build (mwcc -char signed) has it.
    } else {
        // The game is built with `-char signed`; make that explicit on hosts whose default differs (AArch64).
        build.flag("-fsigned-char");
        // PackedFileIndex::listDir casts pointers to u32 (32-bit on the DS). GCC rejects that on 64-bit hosts
        // unless -fpermissive; the oracle never calls listDir. Clang has no equivalent switch (see docs/oracle.md).
        build.flag_if_supported("-fpermissive");
    }
}
