//! The decompilation's source files, for tests that look up what the program does with a name or a number.

use std::collections::BTreeMap;
use std::path::Path;

/// File name to code: every `.cpp` below `$TMDS_DECOMP_DIR/src` but the vendored SDK's, without line comments and with
/// single spaces.
pub fn program_sources() -> BTreeMap<String, String> {
    fn walk(dir: &Path, out: &mut BTreeMap<String, String>) {
        let entries = std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
        for e in entries {
            let path = e.expect("a directory entry").path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if path.is_dir() {
                if name != "vendor" {
                    walk(&path, out);
                }
            } else if name.ends_with(".cpp") {
                let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
                let text = String::from_utf8_lossy(&bytes);
                let code = text.lines().filter_map(|l| l.split("//").next());
                let words: Vec<&str> = code.flat_map(str::split_whitespace).collect();
                out.insert(name, words.join(" "));
            }
        }
    }
    let dir = std::env::var_os("TMDS_DECOMP_DIR")
        .filter(|v| !v.is_empty())
        .expect("TMDS_DECOMP_DIR is not set: this test needs the program's source; see docs/development.md");
    let mut out = BTreeMap::new();
    walk(&Path::new(&dir).join("src"), &mut out);
    assert!(out.len() > 100, "only {} source files", out.len());
    out
}
