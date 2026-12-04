//! Finds the supply profiles in `profiles/` and checks each with the checks of the profile format
//! (`src/kinds/supply/profile/format.rs`, the same file the app reads profiles with): a profile
//! that fails one fails the build, with its file and every problem. Writes `profiles.rs` into
//! `OUT_DIR`: `FILES`, the id and the text of each profile, in file-name order, which the app
//! includes.

use std::fmt::Write as _;
use std::path::Path;

#[allow(
    dead_code,
    reason = "the build only checks profiles; the app uses the rest of the format"
)]
#[path = "src/kinds/supply/profile/format.rs"]
mod format;

fn main() {
    println!("cargo::rerun-if-changed=profiles");
    println!("cargo::rerun-if-changed=src/kinds/supply/profile/format.rs");
    let root = std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR");
    let dir = Path::new(&root).join("profiles");
    let entries = std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("profiles: {e}"));
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry.unwrap_or_else(|e| panic!("profiles: {e}"));
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with('.') {
            names.push(name);
        }
    }
    names.sort();

    let mut files = String::from(
        "/// Each profile of `profiles/`: its id and its text, in file-name order.\n\
         pub(crate) static FILES: &[(&str, &str)] = &[\n",
    );
    let mut problems = Vec::new();
    for name in names {
        let path = dir.join(&name);
        let id = name.strip_suffix(".toml").filter(|_| path.is_file());
        let Some(id) = id else {
            problems.push(format!("profiles/{name}: not a file <id>.toml"));
            continue;
        };
        let text = std::fs::read_to_string(&path);
        let text = text.unwrap_or_else(|e| panic!("profiles/{name}: {e}"));
        if let Err(found) = format::read(id, &text) {
            for problem in found {
                problems.push(format!("profiles/{name}: {problem}"));
            }
            continue;
        }
        let path = path.to_str();
        let path = path.unwrap_or_else(|| panic!("profiles/{name}: the path is not UTF-8"));
        writeln!(files, "    ({id:?}, include_str!({path:?})),").expect("a String takes it");
    }
    files.push_str("];\n");
    if !problems.is_empty() {
        panic!("\n{}", problems.join("\n"));
    }

    let out = std::env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    let out = Path::new(&out).join("profiles.rs");
    std::fs::write(&out, files).unwrap_or_else(|e| panic!("{}: {e}", out.display()));
}
