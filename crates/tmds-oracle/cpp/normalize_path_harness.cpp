// Host glue for tmds-oracle (written for this project; not game code).
//
// Gives Rust a C ABI over the game's own normalizePath ($TMDS_DECOMP_DIR/src/io/file_system.cpp). That function is
// `static inline` in its file, so no other translation unit can call it, and compiling the whole file would drag in
// the FileSystem thread, the zip reader and the SDK's file and message APIs. build.rs therefore cuts the one
// definition out of the game's file at build time into $OUT_DIR/game_normalize_path.inc (never into this
// repository), and this file includes it. The glue has no logic of its own: it calls normalizePath on the
// caller's buffer.
//
// The game is built with mwcc `-char signed` (MSVC's char is signed; build.rs passes -fsigned-char elsewhere), so
// bytes >= 0x80 reach isupper/tolower as negative ints, as on the DS.
//
// isupper/tolower: passing a negative int other than EOF to the host C library's versions is undefined behaviour
// in ISO C (MSVC's debug CRT asserts on it, UBSan reports it). So the game code is given the rule of the C library
// it was built against instead: the decompilation's MSL in its only ("C") locale treats exactly 'A'..'Z' as upper
// case and returns 0 for every other int, negative ones included (MSL `cctype`, see docs/oracle.md). These two
// functions are defined for every int. normalizePath itself (its loop, the separator rule) is still the game's.
#include <nitro.h>
#include <ctype.h>
#include <string.h>

static inline int tmds_msl_isupper(int c) { return c >= 'A' && c <= 'Z'; }
static inline int tmds_msl_tolower(int c) { return (c >= 'A' && c <= 'Z') ? c - 'A' + 'a' : c; }
#undef isupper
#undef tolower
#define isupper tmds_msl_isupper
#define tolower tmds_msl_tolower

#include "game_normalize_path.inc"

extern "C" {

// normalizePath(path), in place. `path` is NUL-terminated (checked by the caller, src/vfs_index.rs).
void tmds_oracle_normalize_path(char* path) {
    normalizePath(path);
}

}  // extern "C"
