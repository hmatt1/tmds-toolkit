//! Compiles selected game sources from a local decompilation checkout for the host.
//!
//! With `TMDS_DECOMP_DIR` unset (CI, or anyone without the decompilation) nothing is compiled: the crate still
//! builds, prints a warning, and every oracle call returns `OracleError::NotBuilt`. With it set, the listed game
//! sources are compiled with `cc` against our own shim headers (`shim/`) and the `tmds_oracle_game` cfg is set.

use std::env;
use std::path::PathBuf;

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
    println!("cargo::rustc-cfg=tmds_oracle_game");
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
