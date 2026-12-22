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
}

/// One `$OUT_DIR/m3/<include>`: items cut verbatim out of one game source, in the order given, each behind a `#line`
/// pointing back at the game's file, and host transformations applied to the cut text only. A transformation is
/// `(exact text, replacement, why)`: the text must occur exactly once in the extract and the line count is kept.
struct M3Extract {
    include: &'static str,
    file: &'static str,
    cuts: Vec<Cut>,
    transforms: &'static [(&'static str, &'static str, &'static str)],
}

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
    vec![
        M3Extract {
            include: "m3_shape_grids.inc",
            file: catalog,
            cuts: vec![EveryLine("static const u8 s_grid_", 58)],
            transforms: &[],
        },
        M3Extract {
            include: "m3_shapes.inc",
            file: catalog,
            cuts: shapes,
            transforms: &[],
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
            transforms: &[],
        },
        M3Extract {
            include: "m3_model_offsets.inc",
            file: piece,
            cuts: offsets,
            transforms: &[],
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
            transforms: &[],
        },
        M3Extract {
            include: "m3_collision_mesh.inc",
            file: mesh,
            cuts: vec![
                One("CollisionMesh::CollisionMesh() : cells(0), hasQueryTransform(0) {"),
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
            transforms: &[(
                "char buf[len + 1];",
                "std::vector<char> tmds_vla(len + 1); char* buf = &tmds_vla[0];  /* tmds-oracle: C++ has no VLA */",
                "the game turns on mwcc's C99 mode for this function's variable-length array; host C++ (MSVC) has none",
            )],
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
            transforms: &[(
                "memset(texts, 0, total * 4);",
                "memset(texts, 0, total * sizeof(char*));  /* tmds-oracle: the DS's pointers are 4 bytes */",
                "the game clears its char* array as total * 4 bytes, which covers only half of it with 8-byte host \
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
            transforms: &[],
        },
    ]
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

    // Never fall back to "": extracts would then be written into the crate directory (tracked files).
    let manifest =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo sets CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"));
    assert!(
        out_dir.is_absolute() && out_dir != manifest && !manifest.starts_with(&out_dir),
        "OUT_DIR {} must be Cargo's build directory, not the crate's",
        out_dir.display()
    );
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
    let line_path = |path: &Path| {
        path.display()
            .to_string()
            .replace('\\', "/")
            .replace('"', "\\\"")
    };
    for e in &extracts {
        let path = src.join(e.file);
        println!("cargo::rerun-if-changed={}", path.display());
        let text = read_latin1(&path);
        let mut items: Vec<(usize, String)> = Vec::new();
        for cut in &e.cuts {
            match cut {
                Cut::One(prefix) => {
                    let item = extract_item(&text, prefix).unwrap_or_else(|why| {
                        panic!(
                            "{}: cutting the item starting with {prefix:?}: {why}; the M3 extraction needs updating \
                             for this checkout",
                            path.display()
                        )
                    });
                    items.push((item.line, item.body.to_owned()));
                }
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
        let mut used = vec![0usize; e.transforms.len()];
        for (_, body) in &mut items {
            for (i, (from, to, why)) in e.transforms.iter().enumerate() {
                assert_eq!(
                    from.lines().count(),
                    to.lines().count(),
                    "transform ({why}) must keep the line count"
                );
                let n = body.matches(from).count();
                if n > 0 {
                    assert_eq!(
                        n,
                        1,
                        "{}: {from:?} occurs {n} times in one item ({why})",
                        path.display()
                    );
                    *body = body.replacen(from, to, 1);
                    used[i] += 1;
                }
            }
        }
        for (i, (from, _, why)) in e.transforms.iter().enumerate() {
            assert_eq!(
                used[i],
                1,
                "{}: the text {from:?} must occur exactly once in the extract ({why})",
                path.display()
            );
        }
        let mut generated = String::new();
        for (line, body) in &items {
            generated.push_str(&format!("#line {line} \"{}\"\n{body}\n", line_path(&path)));
        }
        write_latin1(&dir.join(e.include), &generated);
    }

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
