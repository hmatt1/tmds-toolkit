//! The workspace's own text files are readable: valid UTF-8 without U+FFFD, the character that garbled text leaves behind.

use std::path::{Path, PathBuf};

const TEXT: [&str; 12] = [
    "rs", "md", "toml", "yml", "yaml", "c", "cpp", "h", "wgsl", "html", "json", "lock",
];
/// Build output and local data (see `.gitignore`), at any depth.
const SKIPPED: [&str; 7] = [
    "target",
    "dist",
    "node_modules",
    "rom",
    "corpus",
    "extract",
    "out",
];

fn collect(dir: &Path, files: &mut Vec<PathBuf>) {
    let entries = std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    for entry in entries {
        let entry = entry.expect("a directory entry");
        let (path, name) = (entry.path(), entry.file_name());
        let name = name.to_string_lossy();
        if entry.file_type().expect("a file type").is_dir() {
            // Hidden folders are tools' own, except GitHub's.
            let hidden = name.starts_with('.') && name != ".github";
            // What experiments/gpu-sim/setup.ps1 has fetched.
            let fetched = path.ends_with("gpu-sim/tools");
            if !hidden && !fetched && !SKIPPED.contains(&&*name) {
                collect(&path, files);
            }
        } else if path
            .extension()
            .is_some_and(|e| TEXT.iter().any(|t| e.eq_ignore_ascii_case(t)))
        {
            files.push(path);
        }
    }
}

#[test]
fn no_text_file_is_garbled() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    collect(&root, &mut files);
    let mut bad = Vec::new();
    for path in &files {
        let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        match String::from_utf8(bytes) {
            Err(e) => bad.push(format!("{}: {e}", path.display())),
            Ok(text) => {
                for (i, line) in text.lines().enumerate() {
                    if line.contains('\u{FFFD}') {
                        bad.push(format!("{}:{}: {line}", path.display(), i + 1));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "garbled text:\n{}", bad.join("\n"));
    // The walk really saw the workspace.
    for part in [
        "text_files.rs",
        "README.md",
        "ghosts.md",
        "ci.yml",
        "shader.wgsl",
    ] {
        assert!(files.iter().any(|f| f.ends_with(part)), "{part} not found");
    }
    assert!(files.len() > 150, "only {} files", files.len());
}
