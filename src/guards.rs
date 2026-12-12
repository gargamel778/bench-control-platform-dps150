//! Test only: the guards. What a contributor or their agent must not get wrong fails here instead
//! of waiting for a review. The device list: the ids, the drivers' order and folder names, the doc
//! pages with their heads and their outline, the README rows, the profile reference, the contract
//! checks of every supply. The layers and their imports: the names the shell may not mention, the
//! imports between the layers and of each device page, egui below the interface. The docs: the
//! lines that cite an internal plan, the links and paths the docs name, the pieces the reuse
//! catalog names. The guides for agents: the length and the links of those an agent reads first,
//! no second file of rules for agents, and no normal start or hardware test in those an agent
//! follows. Each scan asserts that what it looks for is not empty, so that a broken source of
//! names or paths cannot let it pass.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use crate::devices::{DeviceEntry, Kind, Source, Status, SupplyEntry, devices, find};
use crate::kinds::supply::profile::tests::ACME_PS6010;
use crate::kinds::supply::{
    MAX_SLOTS, ParamKind, SettingKind, SettingSpec, SupplyField, SupplyInfo,
};
use crate::ui::console::testing::{TEST_BARE, TEST_PSU, TEST_SETTINGS, supply_entry, supply_ids};

/// The checkout, the folder of `Cargo.toml`.
fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// The text of the file `relative` (from the checkout); panics with its path if it cannot be read.
fn read(relative: impl AsRef<Path>) -> String {
    let path = root().join(relative);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The text of a source file above its test module (the line `mod tests {`, `pub(crate) mod
/// tests {` or `pub mod tests {` after `#[cfg(test)]`); the whole text if it has none.
pub(crate) fn production_part(text: &str) -> &str {
    const MODULES: [&str; 3] = ["mod tests {", "pub(crate) mod tests {", "pub mod tests {"];
    let mut start = 0;
    let mut previous = "";
    for line in text.split_inclusive('\n') {
        if MODULES.contains(&line.trim()) && previous.trim() == "#[cfg(test)]" {
            return &text[..start];
        }
        previous = line;
        start += line.len();
    }
    text
}

#[test]
fn the_production_part_ends_at_any_test_module() {
    for module in ["mod tests {", "pub(crate) mod tests {", "pub mod tests {"] {
        let text = format!(
            "fn shipped() {{}}\n\n#[cfg(test)]\n    {module}\n    const NAME: &str = \"x\";\n}}\n"
        );
        let shipped = "fn shipped() {}\n\n#[cfg(test)]\n";
        assert_eq!(production_part(&text), shipped, "{module}");
    }
    // Only after `#[cfg(test)]`, and only a module named `tests`.
    for text in ["mod tests {\n}\n", "#[cfg(test)]\nmod fake {\n}\n"] {
        assert_eq!(production_part(text), text);
    }
}

/// The Rust files under `dir`, in all its folders.
pub(crate) fn rust_files(dir: &Path, files: &mut Vec<PathBuf>) {
    let entries = std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{dir:?}: {e}"));
    for entry in entries {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}

/// Every folder under `src/devices/`, by name, with the id its `mod.rs` gives its `ENTRY` (the
/// line `id: "...",`). A device run from a profile has no folder.
fn device_folders() -> Vec<(String, String)> {
    let dir = root().join("src/devices");
    let entries = std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("{dir:?}: {e}"));
    let mut folders = Vec::new();
    for entry in entries {
        let path = entry.unwrap().path();
        if !path.is_dir() {
            continue;
        }
        let folder = path.file_name().unwrap().to_string_lossy().into_owned();
        let text = read(path.join("mod.rs"));
        let id = text.lines().find_map(|line| {
            let line = line.trim().strip_prefix("id: \"")?;
            line.strip_suffix("\",")
        });
        let id = id.unwrap_or_else(|| panic!("src/devices/{folder}/mod.rs gives no id"));
        folders.push((folder, id.to_string()));
    }
    folders.sort();
    folders
}

/// Lower-case letters and digits in parts joined by single `-`: `^[a-z0-9]+(-[a-z0-9]+)*$`.
fn is_kebab_case(id: &str) -> bool {
    id.split('-').all(|part| {
        let lower = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
        !part.is_empty() && part.bytes().all(lower)
    })
}

#[test]
fn ids_are_unique_kebab_case_and_sorted() {
    let ids: Vec<&str> = devices().iter().map(|entry| entry.id).collect();
    assert!(!ids.is_empty(), "the device list is empty");
    let wrong: Vec<&str> = ids
        .iter()
        .copied()
        .filter(|id| !is_kebab_case(id))
        .collect();
    assert!(wrong.is_empty(), "ids that are not kebab case: {wrong:?}");
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(ids, sorted, "the ids, each once, in their order");
}

/// The lines under a device page's README link: a blank line and a table of one row, the device
/// as the list has it.
fn doc_head(entry: &DeviceEntry) -> [String; 4] {
    let row = format!(
        "| {} | {} | {} | `{}` | {} |",
        entry.maker,
        entry.name,
        entry.kind.label(),
        entry.status.label(),
        entry.transport
    );
    [
        String::new(),
        "| Maker | Model | Kind | Status | Transport |".to_string(),
        "|---|---|---|---|---|".to_string(),
        row,
    ]
}

#[test]
fn every_device_has_its_doc_page_with_a_head_that_agrees() {
    const LINK: &str = "[README](../../README.md)";
    assert!(!devices().is_empty(), "the device list is empty");
    let mut wrong = Vec::new();
    for entry in devices() {
        let page = format!("docs/devices/{}.md", entry.id);
        let Ok(text) = std::fs::read_to_string(root().join(&page)) else {
            wrong.push(format!("{page}: missing"));
            continue;
        };
        let lines: Vec<&str> = text.lines().collect();
        let Some(link) = lines.iter().position(|line| *line == LINK) else {
            wrong.push(format!("{page}: no line {LINK}"));
            continue;
        };
        let head: Vec<&str> = lines.iter().skip(link + 1).take(4).copied().collect();
        let expected = doc_head(entry);
        if head != expected {
            wrong.push(format!(
                "{page}: under the README link\n    {head:?}\n  expected\n    {expected:?}"
            ));
        }
    }
    // Every page belongs to a device of the list.
    let dir = root().join("docs/devices");
    let entries = std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("{dir:?}: {e}"));
    let mut pages = 0;
    for entry in entries {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        let Some(id) = name.strip_suffix(".md") else {
            continue;
        };
        pages += 1;
        if find(id).is_none() {
            wrong.push(format!(
                "docs/devices/{name}: no device of the list has the id {id}"
            ));
        }
    }
    assert!(pages > 0, "docs/devices has no page");
    assert!(wrong.is_empty(), "device pages:\n{}", wrong.join("\n"));
}

/// The cells of a row of a Markdown table, trimmed.
fn cells(row: &str) -> Vec<&str> {
    let inner = row.trim().trim_start_matches('|').trim_end_matches('|');
    inner.split('|').map(str::trim).collect()
}

#[test]
fn every_verified_device_has_its_readme_row() {
    const HEADER: &str = "| Device | Kind | Transport | Status | Tested on |";
    let text = read("README.md");
    let mut lines = text.lines().skip_while(|line| *line != HEADER);
    assert_eq!(
        lines.next(),
        Some(HEADER),
        "README.md has no table of devices"
    );
    let rows: Vec<Vec<&str>> = lines
        .skip(1)
        .take_while(|line| line.starts_with('|'))
        .map(cells)
        .collect();
    assert!(
        !rows.is_empty(),
        "the table of devices in README.md has no row"
    );
    // This fork's table also lists its own DPS-150, `experimental` until its owner compares it at
    // the bench; its row is checked as the others are.
    const LISTED_EXPERIMENTAL: [&str; 1] = ["fnirsi-dps150"];
    let verified: Vec<&DeviceEntry> = devices()
        .iter()
        .filter(|entry| entry.status == Status::Verified || LISTED_EXPERIMENTAL.contains(&entry.id))
        .collect();
    assert!(
        !verified.is_empty(),
        "the list has no device with the status verified"
    );
    let mut wrong = Vec::new();
    // Each verified device has its row, with the entry's link, kind, transport and status.
    for entry in &verified {
        let id = entry.id;
        let target = format!("(docs/devices/{id}.md)");
        let row = rows.iter().find(|row| row[0].ends_with(target.as_str()));
        let Some(row) = row else {
            wrong.push(format!("{id}: no row links docs/devices/{id}.md"));
            continue;
        };
        let link = format!("[{} {}]{target}", entry.maker, entry.name);
        let status = format!("`{}`", entry.status.label());
        let expected = [
            link.as_str(),
            entry.kind.label(),
            entry.transport,
            status.as_str(),
        ];
        let shown: Vec<&str> = row.iter().take(expected.len()).copied().collect();
        if shown != expected {
            wrong.push(format!(
                "{id}: the row has {shown:?}, the list {expected:?}"
            ));
        }
    }
    // Each row links the page of a verified device, and of no other.
    for row in &rows {
        let first = row[0];
        let linked = verified
            .iter()
            .any(|entry| first.ends_with(format!("(docs/devices/{}.md)", entry.id).as_str()));
        if !linked {
            wrong.push(format!(
                "the row {first:?} links the page of no verified device"
            ));
        }
    }
    assert!(wrong.is_empty(), "README rows:\n{}", wrong.join("\n"));
}

/// The fenced ` ```toml ` blocks of a Markdown text, each the lines between its fences.
fn toml_blocks(text: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut block: Option<String> = None;
    for line in text.lines() {
        match &mut block {
            None if line == "```toml" => block = Some(String::new()),
            None => {}
            Some(_) if line == "```" => blocks.extend(block.take()),
            Some(lines) => {
                lines.push_str(line);
                lines.push('\n');
            }
        }
    }
    blocks
}

#[test]
fn the_profile_reference_shows_the_hm310t_profile_as_it_is() {
    const PROFILE: &str = "profiles/hanmatek-hm310t.toml";
    let profile = read(PROFILE);
    assert!(!profile.trim().is_empty(), "{PROFILE} is empty");
    let blocks = toml_blocks(&read("docs/profiles.md"));
    assert!(
        blocks.contains(&profile),
        "docs/profiles.md has no ```toml block that holds {PROFILE} as it is (toml blocks: {})",
        blocks.len()
    );
}

/// Every table and key name of `table`, also those of its arrays of tables.
fn key_names(table: &toml::Table, names: &mut BTreeSet<String>) {
    for (key, value) in table {
        names.insert(key.clone());
        let inner: Vec<&toml::Table> = match value {
            toml::Value::Table(inner) => vec![inner],
            toml::Value::Array(items) => items.iter().filter_map(toml::Value::as_table).collect(),
            _ => Vec::new(),
        };
        for inner in inner {
            key_names(inner, names);
        }
    }
}

#[test]
fn the_profile_reference_names_every_key_of_the_full_test_profile() {
    let table: toml::Table = toml::from_str(ACME_PS6010)
        .unwrap_or_else(|e| panic!("the full test profile does not parse: {e}"));
    let mut names = BTreeSet::new();
    key_names(&table, &mut names);
    assert!(!names.is_empty(), "the full test profile has no key");
    // A name in backticks, or a table's header: `name`, `[name]` or `[[name]]`.
    let reference = read("docs/profiles.md");
    let named = |name: &str| {
        let forms = [
            format!("`{name}`"),
            format!("`[{name}]`"),
            format!("`[[{name}]]`"),
        ];
        forms.iter().any(|form| reference.contains(form.as_str()))
    };
    let missing: Vec<&String> = names.iter().filter(|name| !named(name)).collect();
    assert!(
        missing.is_empty(),
        "docs/profiles.md does not name these keys of the full test profile in backticks: \
         {missing:?}"
    );
}

/// Every id, name and maker of the list and every device folder, in lower case, each once.
pub(crate) fn device_names() -> Vec<String> {
    let entries = devices().iter();
    let mut names: Vec<String> = entries
        .flat_map(|entry| [entry.id, entry.name, entry.maker])
        .map(str::to_lowercase)
        .collect();
    let folders = device_folders().into_iter();
    names.extend(folders.map(|(folder, _)| folder.to_lowercase()));
    names.sort();
    names.dedup();
    names
}

/// Each line of the texts `files` that names one of `names` (lower case), case-insensitively, as
/// `file:line: name: text`.
pub(crate) fn lines_naming(files: &[(PathBuf, String)], names: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    for (file, text) in files {
        for (index, line) in text.lines().enumerate() {
            let lower = line.to_lowercase();
            for name in names.iter().filter(|name| lower.contains(name.as_str())) {
                let (shown, number) = (file.display(), index + 1);
                found.push(format!("{shown}:{number}: {name}: {}", line.trim()));
            }
        }
    }
    found
}

#[test]
fn the_shell_names_no_device() {
    // The shell: every file of `src/app`, the console's own files and every file of `src/core`
    // but `src/core/settings.rs`, whose flat keys stay for the builds of before the device list.
    // Each above its test module.
    const CONSOLE: [&str; 4] = [
        "src/ui/console/mod.rs",
        "src/ui/console/tab_bar.rs",
        "src/ui/console/status_bar.rs",
        "src/ui/console/logs.rs",
    ];
    const SETTINGS: &str = "src/core/settings.rs";
    let mut files = production_parts_under("src/app");
    let core = production_parts_under("src/core").into_iter();
    files.extend(core.filter(|(file, _)| file != Path::new(SETTINGS)));
    files.extend(CONSOLE.map(production_part_of));

    let names = device_names();
    assert!(!names.is_empty(), "the list names no device");
    let found = lines_naming(&files, &names);
    assert!(
        found.is_empty(),
        "names of devices in the shell:\n{}",
        found.join("\n")
    );
}

/// The module of the source file `relative` (from the checkout), by its parts:
/// `src/devices/rigol/mod.rs` is `crate::devices::rigol`, `src/devices/rigol/driver.rs` is
/// `crate::devices::rigol::driver`.
fn module_of(relative: &Path) -> Vec<String> {
    let mut module = vec!["crate".to_string()];
    for part in relative.strip_prefix("src").unwrap_or(relative) {
        let part = part.to_string_lossy();
        module.push(part.strip_suffix(".rs").unwrap_or(&part).to_string());
    }
    if module
        .last()
        .is_some_and(|last| last == "mod" || last == "main")
    {
        module.pop();
    }
    module
}

/// The line `line` trimmed and without a leading `pub`, `pub(crate)` or `pub(super)`.
fn without_visibility(line: &str) -> &str {
    let line = line.trim();
    ["pub(crate) ", "pub(super) ", "pub "]
        .iter()
        .find_map(|visibility| line.strip_prefix(visibility))
        .unwrap_or(line)
}

/// The name of the module the line `mod name {` opens, also with `pub` or `pub(crate)`.
fn opened_module(line: &str) -> Option<&str> {
    without_visibility(line)
        .strip_prefix("mod ")?
        .strip_suffix(" {")
}

/// The modules `src/devices/mod.rs` declares (`mod name;`, also with `pub`) and every device
/// folder: the devices' own code. Everything else of `crate::devices` is the list's own items
/// (`DeviceEntry`, `Status`, `find` and the like).
fn device_modules() -> Vec<String> {
    let text = read("src/devices/mod.rs");
    let declared = text.lines().filter_map(|line| {
        let name = without_visibility(line).strip_prefix("mod ")?;
        name.strip_suffix(';').map(str::to_string)
    });
    let mut modules: Vec<String> = declared.collect();
    let folders = device_folders();
    assert!(!folders.is_empty(), "src/devices has no device folder");
    modules.extend(folders.into_iter().map(|(folder, _)| folder));
    modules.sort();
    modules.dedup();
    modules
}

/// Whether the part of a path after `crate::devices::` is a device's own code: a module of
/// `device_modules` or `*`, a way to all of them. Anything else there is the list's own items;
/// `crate::devices` itself each scan judges on its own.
fn device_code() -> impl Fn(&str) -> bool {
    let modules = device_modules();
    move |next| next == "*" || modules.iter().any(|module| module == next)
}

/// The paths of the use tree at the start of `text` and the bytes it takes: `a::b::{c, d::e}`
/// gives `a::b::c` and `a::b::d::e`; in `a::B { x }` or `a::f(x)` the path ends before the blank
/// or the bracket.
fn use_tree(text: &str) -> (Vec<String>, usize) {
    let bytes = text.as_bytes();
    let blank = |mut at: usize| {
        while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
            at += 1;
        }
        at
    };
    let mut prefix = String::new();
    let mut at = 0;
    loop {
        let start = at;
        let name = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_' || *byte == b'*';
        while bytes.get(at).is_some_and(name) {
            at += 1;
        }
        prefix.push_str(&text[start..at]);
        if !text[at..].starts_with("::") {
            return (vec![prefix], at);
        }
        prefix.push_str("::");
        at += 2;
        if bytes.get(at) != Some(&b'{') {
            continue;
        }
        // A group: each of its trees after the prefix.
        at += 1;
        let mut paths = Vec::new();
        loop {
            at = blank(at);
            match bytes.get(at) {
                None => return (paths, at),
                Some(b'}') => return (paths, at + 1),
                Some(b',') => at += 1,
                Some(_) => {
                    let (inner, used) = use_tree(&text[at..]);
                    paths.extend(inner.into_iter().map(|path| format!("{prefix}{path}")));
                    at += used;
                    // `x as y` and the like: on to the next tree or the end of the group.
                    while bytes
                        .get(at)
                        .is_some_and(|byte| *byte != b',' && *byte != b'}')
                    {
                        at += 1;
                    }
                }
            }
        }
    }
}

/// `path`, which starts with `crate`, `super` or `self`, written from `crate` as seen from the
/// module `module`; `None` for a `super` above the crate.
fn resolve(path: &str, module: &[String]) -> Option<String> {
    let mut parts = path.trim_end_matches("::").split("::").peekable();
    let mut resolved = match parts.peek() {
        Some(&"crate") => {
            parts.next();
            vec!["crate".to_string()]
        }
        _ => module.to_vec(),
    };
    for part in parts {
        match part {
            "self" => {}
            "super" if resolved.len() > 1 => {
                resolved.pop();
            }
            "super" => return None,
            _ => resolved.push(part.to_string()),
        }
    }
    Some(resolved.join("::"))
}

/// Every path the Rust source `text` of the module `module` names from `crate`, `super` or
/// `self`, written from `crate`, with the number of the line it starts on; comments are left
/// out. A group stands for each of its paths: `use super::{model::X, driver};` in
/// `crate::devices::rigol` gives `crate::devices::rigol::model::X` and
/// `crate::devices::rigol::driver`. A `mod name {` block is a module of its own, which ends at
/// the `}` of its indentation, as rustfmt lays it out.
fn crate_paths(text: &str, module: &[String]) -> Vec<(usize, String)> {
    // The code without comments, and where each line starts in it with its module.
    let mut code = String::new();
    let mut lines: Vec<(usize, Vec<String>)> = Vec::new();
    let mut inner: Vec<(usize, String)> = Vec::new();
    for line in text.lines() {
        let indent = line.len() - line.trim_start().len();
        if line.trim() == "}" && inner.last().is_some_and(|(at, _)| *at == indent) {
            inner.pop();
        }
        let mut current = module.to_vec();
        current.extend(inner.iter().map(|(_, name)| name.clone()));
        lines.push((code.len(), current));
        code.push_str(line.split("//").next().unwrap_or_default());
        code.push('\n');
        if let Some(name) = opened_module(line) {
            inner.push((indent, name.to_string()));
        }
    }

    let bytes = code.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    while at < code.len() {
        let rest = &code[at..];
        let starts = ["crate::", "super::", "self::"]
            .iter()
            .any(|start| rest.starts_with(start));
        let joined = at > 0 && {
            let before = bytes[at - 1];
            before.is_ascii_alphanumeric() || before == b'_' || before == b':'
        };
        if !starts || joined {
            at += rest.chars().next().map_or(1, char::len_utf8);
            continue;
        }
        let (paths, used) = use_tree(rest);
        let line = lines.partition_point(|(start, _)| *start <= at) - 1;
        for path in paths {
            if let Some(path) = resolve(&path, &lines[line].1) {
                found.push((line + 1, path));
            }
        }
        at += used.max(1);
    }
    found
}

/// The text of every Rust file under `dir` (from the checkout), with its path from the checkout,
/// in the order of the paths; panics if `dir` has none.
fn files_under(dir: &str) -> Vec<(PathBuf, String)> {
    let mut files = Vec::new();
    rust_files(&root().join(dir), &mut files);
    assert!(!files.is_empty(), "{dir} has no Rust file");
    files.sort();
    let relative = files
        .iter()
        .map(|file| file.strip_prefix(root()).unwrap_or(file));
    relative
        .map(|file| (file.to_path_buf(), read(file)))
        .collect()
}

/// The file `relative` (from the checkout) above its test module (`production_part`), with its
/// path.
pub(crate) fn production_part_of(relative: &str) -> (PathBuf, String) {
    let part = production_part(&read(relative)).to_string();
    (PathBuf::from(relative), part)
}

/// `files_under`, each file's text above its test module (`production_part`): what the build
/// ships.
pub(crate) fn production_parts_under(dir: &str) -> Vec<(PathBuf, String)> {
    let files = files_under(dir).into_iter();
    let parts = files.map(|(file, text)| {
        let part = production_part(&text).to_string();
        (file, part)
    });
    parts.collect()
}

/// Every path the Rust texts `files` name from the crate, as `(file, line, path)`; see
/// `crate_paths`.
fn paths_in(files: Vec<(PathBuf, String)>) -> Vec<(String, usize, String)> {
    let mut paths = Vec::new();
    for (file, text) in files {
        let shown = file.display().to_string();
        for (line, path) in crate_paths(&text, &module_of(&file)) {
            paths.push((shown.clone(), line, path));
        }
    }
    paths
}

/// Every path the Rust files under `dir` (from the checkout) name from the crate, as
/// `(file, line, path)`; see `crate_paths`.
fn paths_under(dir: &str) -> Vec<(String, usize, String)> {
    paths_in(files_under(dir))
}

/// `paths_under` above the test modules (`production_parts_under`).
fn production_paths_under(dir: &str) -> Vec<(String, usize, String)> {
    paths_in(production_parts_under(dir))
}

#[test]
fn no_device_folder_imports_another() {
    let folders: Vec<String> = device_folders()
        .into_iter()
        .map(|(folder, _)| folder)
        .collect();
    assert!(!folders.is_empty(), "src/devices has no device folder");
    let mut wrong = Vec::new();

    // A device folder takes its own modules and the types of the list, no other device's code
    // (`device_code`), and no way to all of them (`crate::devices` itself or `*` of it).
    let device = device_code();
    let mut into_the_list = 0;
    for folder in &folders {
        for (file, line, path) in paths_under(&format!("src/devices/{folder}")) {
            let parts: Vec<&str> = path.split("::").collect();
            if parts.get(1) != Some(&"devices") {
                continue;
            }
            match parts.get(2).copied() {
                Some(next) if next == folder.as_str() => {}
                Some(next) if !device(next) => into_the_list += 1,
                _ => wrong.push(format!("{file}:{line}: {path}")),
            }
        }
    }
    // Every folder's `mod.rs` takes `DeviceEntry` and the like from the list: a scan that finds
    // none of them could not find another device either.
    assert!(into_the_list > 0, "no path into the device list was found");

    // The kinds know no device; the protocols and the transports know neither. The shell sends
    // typed commands and knows no protocol (`src/ui`: the test below). The core knows no device,
    // no kind and no protocol, not even in its tests: the settings keep the scope's slots as read.
    for (dir, banned) in [
        ("src/kinds", &["devices"][..]),
        ("src/protocol", &["devices", "kinds"][..]),
        ("src/transport", &["devices", "kinds"][..]),
        ("src/app", &["protocol"][..]),
        ("src/core", &["devices", "kinds", "protocol"][..]),
    ] {
        for (file, line, path) in paths_under(dir) {
            if path
                .split("::")
                .nth(1)
                .is_some_and(|layer| banned.contains(&layer))
            {
                wrong.push(format!("{file}:{line}: {path}"));
            }
        }
    }

    // The shell, above its test modules, takes the list's own items and no device, no way to all
    // of them (`*` of the list), no transport and no protocol. Its tests may name a device.
    let mut shell_into_the_list = 0;
    for (file, line, path) in production_paths_under("src/app") {
        let parts: Vec<&str> = path.split("::").collect();
        match (parts.get(1).copied(), parts.get(2).copied()) {
            (Some("transport" | "protocol"), _) => wrong.push(format!("{file}:{line}: {path}")),
            (Some("devices"), Some(next)) if device(next) => {
                wrong.push(format!("{file}:{line}: {path}"));
            }
            (Some("devices"), _) => shell_into_the_list += 1,
            _ => {}
        }
    }
    // The shell takes `DeviceEntry` and `Kind` from the list: a scan that finds none of them could
    // not find a device either.
    assert!(
        shell_into_the_list > 0,
        "no path of src/app into the device list was found"
    );
    assert!(
        wrong.is_empty(),
        "imports across the layers:\n{}",
        wrong.join("\n")
    );
}

/// The one device of `entries`, the list's devices of the kind `what`. The page of the kind
/// serves one device: another one needs a page of its own.
fn the_one<'a>(entries: &[&'a DeviceEntry], what: &str) -> &'a DeviceEntry {
    match entries {
        [entry] => entry,
        [] => panic!("the list has no {what}"),
        _ => panic!(
            "the list has {} {what}s, but the {what} page serves one device: another {what} \
             needs a page of its own and its row in `pages` of \
             `a_device_page_imports_only_its_own_device`",
            entries.len()
        ),
    }
}

#[test]
fn a_second_scope_or_meter_asks_for_a_page_of_its_own() {
    for (is, what) in [
        (Kind::is_scope as fn(&Kind) -> bool, "scope"),
        (Kind::is_meter, "meter"),
    ] {
        let entry = devices().iter().find(|entry| is(&entry.kind));
        let entry = entry.unwrap_or_else(|| panic!("the list has no {what}"));
        let caught = std::panic::catch_unwind(|| the_one(&[entry, entry], what));
        let payload = caught.expect_err(what);
        let message = payload
            .downcast_ref::<String>()
            .cloned()
            .unwrap_or_default();
        let expected = format!(
            "the list has 2 {what}s, but the {what} page serves one device: another {what} needs \
             a page of its own and its row in `pages` of \
             `a_device_page_imports_only_its_own_device`"
        );
        assert!(message.contains(&expected), "{message}");
    }
}

#[test]
fn a_device_page_imports_only_its_own_device() {
    // The folder of the one device of a kind, by its entry's id.
    let folders = device_folders();
    let own = |is: fn(&Kind) -> bool, what: &str| -> String {
        let entries: Vec<&DeviceEntry> = devices().iter().filter(|e| is(&e.kind)).collect();
        let id = the_one(&entries, what).id;
        let folder = folders.iter().find(|(_, of)| of == id);
        let (folder, _) = folder.unwrap_or_else(|| panic!("{id} has no device folder"));
        folder.clone()
    };
    // The pages of the scope, the meter and the multimeter take the list's own items and their
    // device's model; their instrument (`instrument.rs` or `instrument/`) also its worker and its
    // demo data. The supply page serves every supply: the list's own items only. Above the test
    // modules.
    let pages = [
        ("src/ui/console/scope", Some(own(Kind::is_scope, "scope"))),
        ("src/ui/console/meter", Some(own(Kind::is_meter, "meter"))),
        (
            "src/ui/console/multimeter",
            Some(own(Kind::is_multimeter, "multimeter")),
        ),
        ("src/ui/console/supply", None),
    ];
    let device = device_code();
    let mut wrong = Vec::new();
    for (page, own) in pages {
        let (mut listed, mut models, mut workers) = (0, 0, 0);
        for (file, line, path) in production_paths_under(page) {
            let parts: Vec<&str> = path.split("::").collect();
            if parts.get(1) != Some(&"devices") {
                continue;
            }
            let rest = Path::new(&file).strip_prefix(page).unwrap_or(Path::new(""));
            let instrument = rest.starts_with("instrument") || rest == Path::new("instrument.rs");
            let allowed: &[&str] = if instrument {
                &["model", "runtime", "demo"]
            } else {
                &["model"]
            };
            match (parts.get(2).copied(), parts.get(3).copied()) {
                (Some(next), _) if !device(next) => listed += 1,
                (Some(next), Some(module))
                    if own.as_deref() == Some(next) && allowed.contains(&module) =>
                {
                    match module {
                        "model" => models += 1,
                        "runtime" => workers += 1,
                        _ => {}
                    }
                }
                _ => wrong.push(format!("{file}:{line}: {path}")),
            }
        }
        // Each page takes `DeviceEntry` from the list, each page of one device its model and its
        // instrument its worker: a scan that finds none of them could not find another.
        assert!(listed > 0, "{page}: no path into the device list was found");
        if own.is_some() {
            assert!(
                models > 0,
                "{page}: no path into its device's model was found"
            );
            assert!(
                workers > 0,
                "{page}: no path of its instrument to its worker was found"
            );
        }
    }
    assert!(
        wrong.is_empty(),
        "a device page imports what is not its own:\n{}",
        wrong.join("\n")
    );
}

#[test]
fn no_worker_names_egui() {
    // The devices, the kinds and the core run on the workers or below them: no line above their
    // test modules names egui, a comment neither. The import scans see `crate::` paths only.
    let mut lines = 0;
    let mut wrong = Vec::new();
    for dir in ["src/devices", "src/kinds", "src/core"] {
        for (file, text) in production_parts_under(dir) {
            for (index, line) in text.lines().enumerate() {
                lines += 1;
                if line.to_lowercase().contains("egui") {
                    let (shown, number) = (file.display(), index + 1);
                    wrong.push(format!("{shown}:{number}: {}", line.trim()));
                }
            }
        }
    }
    assert!(lines > 0, "no line of the workers' layers was read");
    assert!(
        wrong.is_empty(),
        "egui named below the interface:\n{}",
        wrong.join("\n")
    );
}

#[test]
fn ui_imports_neither_protocol_nor_transport() {
    let mut wrong = Vec::new();
    for (file, line, path) in paths_under("src/ui") {
        let layer = path.split("::").nth(1);
        if matches!(layer, Some("protocol" | "transport")) {
            wrong.push(format!("{file}:{line}: {path}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "the interface reaches into protocol or transport:\n{}",
        wrong.join("\n")
    );
}

#[test]
fn the_shared_interface_imports_no_device() {
    // The pages of the scope, the meter and the multimeter draw their own device, and the bench
    // of the tests may name any; every other file of the interface takes only the list's own
    // items, no device's code (`device_code`) and no way to all of them (`crate::devices` itself
    // or `*` of it).
    const OWN: [&str; 4] = [
        "src/ui/console/scope",
        "src/ui/console/meter",
        "src/ui/console/multimeter",
        "src/ui/console/testing.rs",
    ];
    let device = device_code();
    let mut shared = 0;
    let mut into_the_list = 0;
    let mut wrong = Vec::new();
    for (file, text) in production_parts_under("src/ui") {
        if OWN.iter().any(|own| file.starts_with(own)) {
            continue;
        }
        shared += 1;
        let shown = file.display();
        for (line, path) in crate_paths(&text, &module_of(&file)) {
            let parts: Vec<&str> = path.split("::").collect();
            if parts.get(1) != Some(&"devices") {
                continue;
            }
            match parts.get(2).copied() {
                Some(next) if !device(next) => into_the_list += 1,
                _ => wrong.push(format!("{shown}:{line}: {path}")),
            }
        }
    }
    assert!(shared > 0, "src/ui has no shared file");
    // The tab bar takes `DeviceEntry` and the like from the list: a scan that finds none of them
    // could not find a device either.
    assert!(into_the_list > 0, "no path into the device list was found");
    assert!(
        wrong.is_empty(),
        "the shared interface imports a device:\n{}",
        wrong.join("\n")
    );
}

#[test]
fn the_contract_check_takes_what_a_supply_lacks() {
    let Some(bare) = TEST_BARE.kind.supply() else {
        panic!("{} is no supply", TEST_BARE.id);
    };
    let id = TEST_BARE.id;
    assert_eq!(contract_problems(id, bare), Vec::<String>::new());

    // The bare supply's info with `missing` in place of its own.
    let lacking = |missing: &'static [SupplyField]| -> &'static SupplyInfo {
        Box::leak(Box::new(SupplyInfo {
            missing,
            ..*bare.info
        }))
    };
    let without_voltage = SupplyEntry {
        info: lacking(&[SupplyField::Voltage]),
        ..*bare
    };
    let opp_twice = SupplyEntry {
        info: lacking(&[SupplyField::Opp, SupplyField::Opp]),
        ..*bare
    };
    // A supply without trips whose demo has a trip state.
    let Source::Driver {
        connect, revision, ..
    } = bare.source
    else {
        panic!("{id} has no driver");
    };
    let tripping = SupplyEntry {
        source: Source::Driver {
            connect,
            demo: || {
                let bare = TEST_BARE.kind.supply().expect("a supply");
                let mut demo = bare.demo();
                demo.trip = vec!["OVP".to_string()];
                demo
            },
            revision,
        },
        ..*bare
    };
    for (what, entry) in [
        ("without voltage", without_voltage),
        ("OPP twice", opp_twice),
        ("a trip without trips", tripping),
    ] {
        let problems = contract_problems(id, &entry);
        assert_eq!(problems.len(), 1, "{what}: {problems:?}");
        assert!(
            problems[0].starts_with("test-bare: "),
            "{what}: {problems:?}"
        );
    }
}

#[test]
fn the_contract_check_takes_the_settings() {
    let Some(psu) = TEST_PSU.kind.supply() else {
        panic!("{} is no supply", TEST_PSU.id);
    };
    let id = TEST_PSU.id;
    assert!(!psu.info.settings.is_empty());
    assert_eq!(contract_problems(id, psu), Vec::<String>::new());

    // The made-up supply with `settings` in place of its own, its demo unchanged.
    let with = |settings: Vec<SettingSpec>| -> SupplyEntry {
        let settings: &'static [SettingSpec] = settings.leak();
        let info = SupplyInfo {
            settings,
            ..*psu.info
        };
        SupplyEntry {
            info: Box::leak(Box::new(info)),
            ..*psu
        }
    };
    let number = |step: f64, min: f64, max: f64| SettingSpec {
        kind: SettingKind::Number {
            unit: "V",
            decimals: 2,
            step,
            min,
            max,
        },
        ..TEST_SETTINGS[0]
    };
    let mut twice = TEST_SETTINGS.to_vec();
    twice[1].key = twice[0].key;
    let mut bounds = TEST_SETTINGS.to_vec();
    bounds[0] = number(0.1, 20.0, 1.0);
    let mut step = TEST_SETTINGS.to_vec();
    step[0] = number(0.0, 1.0, 20.0);
    let mut level = TEST_SETTINGS.to_vec();
    level[2].kind = SettingKind::Level { max: 0 };
    let mut decimals = TEST_SETTINGS.to_vec();
    decimals[0].kind = SettingKind::Number {
        unit: "V",
        decimals: 7,
        step: 0.1,
        min: 1.0,
        max: 20.0,
    };
    // One setting fewer than its demo's data and wide data have values for: two problems.
    let fewer = TEST_SETTINGS[..3].to_vec();
    for (what, settings, count) in [
        ("a key twice", twice, 1),
        ("bounds the wrong way round", bounds, 1),
        ("no step", step, 1),
        ("seven decimals", decimals, 1),
        ("a level up to 0", level, 1),
        ("fewer settings than values", fewer, 2),
    ] {
        let problems = contract_problems(id, &with(settings));
        assert_eq!(problems.len(), count, "{what}: {problems:?}");
        let ours = problems
            .iter()
            .all(|problem| problem.starts_with("test-psu: "));
        assert!(ours, "{what}: {problems:?}");
    }
}

/// What is wrong with the supply `supply` of the id `id`, one line each: its slots against the
/// page's tiles, the fields it lacks, its connection parameters, its settings' keys and bounds,
/// and its demo against its `SupplyInfo` (the presets against its slots, a trip state without
/// trips, the values of the rows and of the settings).
pub(crate) fn contract_problems(id: &str, supply: &SupplyEntry) -> Vec<String> {
    let info = supply.info;
    let mut wrong = Vec::new();
    if info.slots > MAX_SLOTS {
        let slots = info.slots;
        wrong.push(format!(
            "{id}: {slots} slots, the page has {MAX_SLOTS} tiles"
        ));
    }
    // Only OVP, OCP and OPP may be missing, each once: voltage and current every supply has.
    for (index, field) in info.missing.iter().enumerate() {
        let label = field.label();
        if matches!(field, SupplyField::Voltage | SupplyField::Current) {
            wrong.push(format!("{id}: lacks the {label}, which every supply has"));
        } else if info.missing[..index].contains(field) {
            wrong.push(format!("{id}: lacks the {label} twice"));
        }
    }
    let mut keys = BTreeSet::new();
    for (index, param) in info.connection.iter().enumerate() {
        let key = param.key;
        if !keys.insert(key) {
            wrong.push(format!("{id}: the key {key} twice"));
        }
        // The settings keep the port under `port`; nothing else may take that key.
        if (param.kind == ParamKind::Port) != (key == "port") {
            wrong.push(format!(
                "{id}: {key}: `port` is the key of the port and only its"
            ));
        }
        // The page draws one number beside the number before it, in that one's row.
        if param.beside {
            match index.checked_sub(1).map(|before| &info.connection[before]) {
                None => wrong.push(format!("{id}: {key} is beside, but the first")),
                Some(before) if before.kind == ParamKind::Port => {
                    wrong.push(format!("{id}: {key} is beside the port"));
                }
                Some(before) if before.beside => {
                    let other = before.key;
                    wrong.push(format!("{id}: {key} is beside {other}, itself beside"));
                }
                Some(_) => {}
            }
        }
    }
    // The page names each setting's control by its key, and steps a number or a level between
    // its bounds.
    let mut setting_keys = BTreeSet::new();
    for setting in info.settings {
        let key = setting.key;
        if key.is_empty() || !setting_keys.insert(key) {
            wrong.push(format!("{id}: the setting key {key:?} is empty or twice"));
        }
        let problem = match setting.kind {
            SettingKind::Number { min, max, .. }
                if !(min.is_finite() && max.is_finite() && min <= max) =>
            {
                Some(format!("its bounds {min} to {max}"))
            }
            SettingKind::Number { step, .. } if !(step.is_finite() && step > 0.0) => {
                Some(format!("its step {step}"))
            }
            // Its resolution is one unit of its last decimal; more than 6 make it vanish.
            SettingKind::Number { decimals, .. } if decimals > 6 => {
                Some(format!("{decimals} decimals, at most 6"))
            }
            SettingKind::Level { max: 0 } => Some("a level up to 0".to_string()),
            SettingKind::Number { .. } | SettingKind::Level { .. } | SettingKind::Toggle => None,
        };
        if let Some(problem) = problem {
            wrong.push(format!("{id}: the setting {key} has {problem}"));
        }
    }
    let demo = supply.demo();
    if !info.has_trips && !demo.trip.is_empty() {
        let trip = &demo.trip;
        wrong.push(format!(
            "{id}: the demo trips {trip:?}, but the supply has no trips"
        ));
    }
    for (what, data) in [("data", &demo.data), ("wide data", &demo.wide)] {
        for (values, has, rows) in [
            ("presets", data.presets.len(), info.slots),
            (
                "protection values",
                data.protection_values.len(),
                info.protection_rows.len(),
            ),
            (
                "device values",
                data.device_values.len(),
                info.device_rows.len(),
            ),
            ("settings", data.settings.len(), info.settings.len()),
        ] {
            if has != rows {
                wrong.push(format!(
                    "{id}: the demo's {what} has {has} {values}, not {rows}"
                ));
            }
        }
    }
    wrong
}

#[test]
fn every_supply_entry_passes_the_contract_checks() {
    // Every supply of the list and the test profiles (`supply_ids`), so that the checks also
    // run on a supply that lacks every part a supply may lack.
    let ids = supply_ids();
    let listed = ids.iter().filter(|id| find(id).is_some()).count();
    assert!(listed > 0, "the list has no supply");
    let wrong: Vec<String> = ids
        .into_iter()
        .flat_map(|id| contract_problems(id, supply_entry(id)))
        .collect();
    assert!(wrong.is_empty(), "supply contract:\n{}", wrong.join("\n"));
}

/// The files in `dir` (from the checkout) that `keep` takes, also in its folders if `deep`, as
/// paths from the checkout; none if `dir` does not exist (yet).
fn files_in(dir: &str, deep: bool, keep: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut folders = vec![root().join(dir)];
    while let Some(folder) = folders.pop() {
        let entries = match std::fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => panic!("{}: {e}", folder.display()),
        };
        for entry in entries {
            let path = entry.unwrap().path();
            if path.is_dir() {
                if deep {
                    folders.push(path);
                }
            } else if keep(&path) {
                files.push(path.strip_prefix(root()).unwrap().to_path_buf());
            }
        }
    }
    files
}

/// Whether the file `path` ends in `.` and `extension`.
fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension().is_some_and(|own| own == extension)
}

/// The Markdown the doc guards read, as paths from the checkout, sorted: the root's `*.md` but
/// `CHANGELOG.md` (history), `docs/*.md`, everything under `docs/contributing/`, `docs/manual/`,
/// `docs/devices/` and `.gitlab/`, and every `AGENTS.md` under `src/`. Never `docs/superpowers/`
/// or `docs/research/`: the maintainer's checkout has them, clones and CI do not.
fn tracked_markdown() -> Vec<PathBuf> {
    const TREES: [&str; 4] = [
        "docs/contributing",
        "docs/manual",
        "docs/devices",
        ".gitlab",
    ];
    let markdown = |path: &Path| has_extension(path, "md");
    let not_history = |path: &Path| markdown(path) && !path.ends_with("CHANGELOG.md");
    let agents = |path: &Path| path.ends_with("AGENTS.md");
    let mut files = files_in("", false, not_history);
    files.extend(files_in("docs", false, markdown));
    for dir in TREES {
        files.extend(files_in(dir, true, markdown));
    }
    files.extend(files_in("src", true, agents));
    files.sort();
    files
}

/// The words that cite a plan by its numbers (`cites_an_internal_plan`).
const PLAN_WORDS: [&str; 4] = ["deviation", "ruling", "milestone", "task"];

/// Whether `line` cites an internal plan: a word of `PLAN_WORDS` in any case, also in the plural,
/// then spaces and a number, with at most one letter right before it (`R2`); or `gate` in any
/// case, then spaces and a capital `A`, `B` or `C` that ends a word. The word starts a word of the
/// line. No word of this file stands that way before a number or a letter, so the scan passes it.
fn cites_an_internal_plan(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    let (lower, line) = (lower.as_bytes(), line.as_bytes());
    let joined = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';
    // The index after the spaces or tabs at `at`; `None` without one.
    let spaces_end = |at: usize| {
        let rest = lower.get(at..).unwrap_or_default();
        let spaces = rest
            .iter()
            .take_while(|byte| matches!(byte, b' ' | b'\t'))
            .count();
        Some(at + spaces).filter(|end| *end > at)
    };
    (0..lower.len()).any(|start| {
        if start > 0 && joined(&lower[start - 1]) {
            return false;
        }
        let rest = &lower[start..];
        let numbered = PLAN_WORDS.iter().any(|word| {
            let Some(after) = rest.strip_prefix(word.as_bytes()) else {
                return false;
            };
            let plural = usize::from(after.first() == Some(&b's'));
            let Some(at) = spaces_end(start + word.len() + plural) else {
                return false;
            };
            let letter = usize::from(lower.get(at).is_some_and(u8::is_ascii_lowercase));
            lower.get(at + letter).is_some_and(u8::is_ascii_digit)
        });
        let lettered = rest.starts_with(b"gate")
            && spaces_end(start + 4).is_some_and(|at| {
                matches!(line.get(at), Some(b'A' | b'B' | b'C'))
                    && !line.get(at + 1).is_some_and(joined)
            });
        numbered || lettered
    })
}

#[test]
fn a_plan_is_cited_by_a_word_and_its_number() {
    // Built from parts, so that this file cites nothing.
    let [deviation, ruling, milestone, task] = PLAN_WORDS;
    let gate = "Gate";
    let cited = [
        format!("// Reset stays armed ({deviation} 5)."),
        format!("/// {}s 6 and 29", deviation.to_uppercase()),
        format!("as {ruling} P1 says"),
        format!("({milestone} 1, not this page)"),
        format!("the fit tests of {}s 5 to 8", task.to_uppercase()),
        format!("see\t{task} 7b"),
        format!("{gate} B"),
        format!("# {} C.", gate.to_lowercase()),
    ];
    for line in &cited {
        assert!(cites_an_internal_plan(line), "{line}");
    }
    let plain = [
        "the ruling of the court".to_string(),
        "a task for later; 3 more".to_string(),
        "milestones, tasks and gates".to_string(),
        format!("multi{task} 3"),
        format!("{task}3 and {task}_4"),
        format!("{gate} a, {gate} Bravo, navi{} B", gate.to_lowercase()),
        String::new(),
    ];
    for line in &plain {
        assert!(!cites_an_internal_plan(line), "{line}");
    }
}

#[test]
fn no_tracked_text_cites_an_internal_plan() {
    // Agents copy comments with the code they copy, and a clone has no planning documents: a
    // comment or a guide says its reason in words, not by a plan's number for it.
    let mut texts = files_under("src");
    let markdown = tracked_markdown();
    assert!(!markdown.is_empty(), "no tracked Markdown was found");
    let toml = |path: &Path| has_extension(path, "toml");
    let profiles = files_in("profiles", false, toml);
    assert!(!profiles.is_empty(), "profiles/ has no profile");
    let more = [PathBuf::from("CHANGELOG.md"), PathBuf::from("build.rs")];
    for file in markdown.into_iter().chain(profiles).chain(more) {
        let text = read(&file);
        texts.push((file, text));
    }
    texts.sort();

    let mut wrong = Vec::new();
    for (file, text) in &texts {
        for (index, line) in text.lines().enumerate() {
            if cites_an_internal_plan(line) {
                let (shown, number) = (file.display(), index + 1);
                wrong.push(format!("{shown}:{number}: {}", line.trim()));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} lines cite an internal plan by its numbers; say the reason in words:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn the_tracked_markdown_is_the_docs_and_the_guides() {
    let files = tracked_markdown();
    for file in [
        "README.md",
        "AGENTS.md",
        "CONTRIBUTING.md",
        "docs/architecture.md",
        "docs/profiles.md",
        "docs/manual/README.md",
        "docs/devices/sim-psu.md",
        ".gitlab/merge_request_templates/Device.md",
    ] {
        assert!(files.contains(&PathBuf::from(file)), "{file}: {files:?}");
    }
    // History, the maintainer's planning folders and the fonts' notes are not scanned.
    for file in &files {
        assert!(has_extension(file, "md"), "{}", file.display());
        assert!(!file.ends_with("CHANGELOG.md"), "{}", file.display());
        for outside in ["docs/superpowers", "docs/research", "assets", "target"] {
            assert!(!file.starts_with(outside), "{}", file.display());
        }
    }
    let mut sorted = files.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(files, sorted, "sorted, each once");
}

/// The lines of the Markdown `text` outside its fenced code blocks, each with its number (from
/// 1). A fence is a line of at least three backticks or tildes, also indented (in a list item);
/// it ends at a line of at least as many of the same character and nothing else.
fn prose_lines(text: &str) -> Vec<(usize, &str)> {
    let mut lines = Vec::new();
    let mut fence: Option<(char, usize)> = None;
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        let run = |mark: char| trimmed.chars().take_while(|&c| c == mark).count();
        match fence {
            Some((mark, length)) => {
                if run(mark) >= length && trimmed.chars().all(|c| c == mark) {
                    fence = None;
                }
            }
            None => {
                // Backticks with another backtick after them on the line are code, no fence.
                let opens = |mark: char| {
                    let length = run(mark);
                    length >= 3 && !(mark == '`' && trimmed[length..].contains('`'))
                };
                match ['`', '~'].into_iter().find(|&mark| opens(mark)) {
                    Some(mark) => fence = Some((mark, run(mark))),
                    None => lines.push((index + 1, line)),
                }
            }
        }
    }
    lines
}

/// The paragraphs of the Markdown `text` outside its fenced code blocks: runs of lines without a
/// blank line or a fence between them, each with the number of its first line and its lines
/// joined by `\n`.
fn paragraphs(text: &str) -> Vec<(usize, String)> {
    let mut paragraphs: Vec<(usize, String)> = Vec::new();
    let mut last = 0;
    for (number, line) in prose_lines(text) {
        if line.trim().is_empty() {
            continue;
        }
        match paragraphs.last_mut() {
            Some((_, paragraph)) if number == last + 1 => {
                paragraph.push('\n');
                paragraph.push_str(line);
            }
            _ => paragraphs.push((number, line.to_string())),
        }
        last = number;
    }
    paragraphs
}

/// The code spans of `paragraph`: the bytes of each, its backticks included, and its text. A run
/// of backticks opens a span that the next run of as many closes; a run without such a run after
/// it is text. A line break in a span is a blank, and the blanks around its text go.
fn code_spans(paragraph: &str) -> Vec<(std::ops::Range<usize>, String)> {
    let bytes = paragraph.as_bytes();
    let run_at = |at: usize| bytes[at..].iter().take_while(|&&byte| byte == b'`').count();
    let mut spans = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != b'`' {
            at += 1;
            continue;
        }
        let opening = run_at(at);
        let start = at + opening;
        let mut search = start;
        let mut close = None;
        while search < bytes.len() {
            if bytes[search] != b'`' {
                search += 1;
                continue;
            }
            let length = run_at(search);
            if length == opening {
                close = Some(search);
                break;
            }
            search += length;
        }
        let Some(end) = close else {
            at = start;
            continue;
        };
        let text = paragraph[start..end].replace('\n', " ");
        spans.push((at..end + opening, text.trim().to_string()));
        at = end + opening;
    }
    spans
}

/// The target at the start of `rest`, the text after `](` or `]:`: up to a blank or the bracket
/// that closes the link (a title after it is not part of it); `<target>` without its angle
/// brackets.
fn link_target(rest: &str) -> String {
    if let Some(inner) = rest.strip_prefix('<') {
        return inner.split('>').next().unwrap_or_default().to_string();
    }
    let mut depth = 0usize;
    let end = rest.char_indices().find(|&(_, c)| match c {
        '(' => {
            depth += 1;
            false
        }
        ')' if depth == 0 => true,
        ')' => {
            depth -= 1;
            false
        }
        c => c.is_whitespace(),
    });
    rest[..end.map_or(rest.len(), |(at, _)| at)].to_string()
}

/// The link targets of the Markdown `text`, each with the number of its line: of `[text](target)`
/// and `![alt](target)`, also with the text over several lines, and of a reference
/// `[label]: target`. A link in a code span or a fenced block is none.
fn markdown_links(text: &str) -> Vec<(usize, String)> {
    let mut links = Vec::new();
    for (first, paragraph) in paragraphs(text) {
        // The paragraph with its code spans blanked out; the lines and offsets stay.
        let mut plain = paragraph.clone().into_bytes();
        for (span, _) in code_spans(&paragraph) {
            for byte in &mut plain[span] {
                if *byte != b'\n' {
                    *byte = b' ';
                }
            }
        }
        let plain = String::from_utf8(plain).expect("spans end at backticks");
        let line_of = |at: usize| first + plain[..at].matches('\n').count();
        let mut from = 0;
        while let Some(found) = plain[from..].find("](") {
            let start = from + found + 2;
            from = start;
            if plain[..start].contains('[') {
                links.push((line_of(start), link_target(&plain[start..])));
            }
        }
        for (index, line) in plain.lines().enumerate() {
            let Some(rest) = line.trim_start().strip_prefix('[') else {
                continue;
            };
            if let Some((label, target)) = rest.split_once("]:")
                && !label.is_empty()
                && !label.contains(']')
            {
                links.push((first + index, link_target(target.trim_start())));
            }
        }
    }
    links.sort();
    links
}

/// The folders a path a doc names starts with (`backticked_paths`).
const PATH_STARTS: [&str; 5] = ["src/", "docs/", "profiles/", "scripts/", ".gitlab/"];

/// Whether `word`, without a `/`, is the name of a file of the root: a name that starts with a
/// capital and ends in `.md`, `.toml` or `.lock` (`README.md`, `Cargo.toml`), a license file, or
/// one of the root's files in lower case.
fn is_root_file(word: &str) -> bool {
    const LOWER: [&str; 4] = ["build.rs", "deny.toml", ".gitlab-ci.yml", ".gitignore"];
    let name = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    let capital = word.starts_with(|c: char| c.is_ascii_uppercase())
        && word.chars().all(name)
        && [".md", ".toml", ".lock"]
            .iter()
            .any(|end| word.ends_with(end));
    capital || word.starts_with("LICENSE-") || LOWER.contains(&word)
}

/// The words of `text`: its parts between blanks, a blank inside `{...}` kept.
fn words(text: &str) -> Vec<&str> {
    let mut words = Vec::new();
    let (mut depth, mut start) = (0usize, None);
    for (at, c) in text.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if c.is_whitespace() && depth == 0 {
            words.extend(start.take().map(|from| &text[from..at]));
        } else if start.is_none() {
            start = Some(at);
        }
    }
    words.extend(start.map(|from| &text[from..]));
    words
}

/// `text` with each `{a,b}` group expanded: `src/app/{mod,demo}.rs` is `src/app/mod.rs` and
/// `src/app/demo.rs`.
fn expand_braces(text: &str) -> Vec<String> {
    let group = text
        .find('{')
        .and_then(|open| Some((open, open + text[open..].find('}')?)));
    let Some((open, close)) = group else {
        return vec![text.to_string()];
    };
    let (head, tail) = (&text[..open], &text[close + 1..]);
    let items = text[open + 1..close].split(',');
    items
        .flat_map(|item| expand_braces(&format!("{head}{}{tail}", item.trim())))
        .collect()
}

/// `word` without a line after it: `src/main.rs:9` and `src/main.rs:9-12` are `src/main.rs`, and
/// a `:` at its end goes too.
fn without_line(word: &str) -> &str {
    let word = word.strip_suffix(':').unwrap_or(word);
    let number = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    match word.rsplit_once(':') {
        Some((path, lines)) if lines.split('-').all(number) => path,
        _ => word,
    }
}

/// The paths the Markdown `text` names in backticks, each with the number of its line: every word
/// of a code span that starts with a folder of `PATH_STARTS` or is the name of a file of the root
/// (`is_root_file`), a group `{a,b}` expanded and a line after it (`:9`) left out. A span with
/// `<`, `*` or `...` is a pattern, no path; a fenced block is no span.
fn backticked_paths(text: &str) -> Vec<(usize, String)> {
    let mut paths = Vec::new();
    for (first, paragraph) in paragraphs(text) {
        for (span, code) in code_spans(&paragraph) {
            if ["<", "*", "..."].iter().any(|mark| code.contains(mark)) {
                continue;
            }
            let line = first + paragraph[..span.start].matches('\n').count();
            for word in words(&code).into_iter().map(without_line) {
                let rooted = !word.contains('/') && is_root_file(word);
                if rooted || PATH_STARTS.iter().any(|start| word.starts_with(start)) {
                    paths.extend(expand_braces(word).into_iter().map(|path| (line, path)));
                }
            }
        }
    }
    paths
}

/// The level and the text of the heading `line` (`## Limits` is 2 and `Limits`), without the
/// `#`s that may close it; `None` for any other line.
fn heading(line: &str) -> Option<(usize, &str)> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    let rest = &line[indent..];
    let level = rest.bytes().take_while(|&byte| byte == b'#').count();
    let after = &rest[level..];
    let blank = after.is_empty() || after.starts_with([' ', '\t']);
    if indent > 3 || !(1..=6).contains(&level) || !blank {
        return None;
    }
    let content = after.trim();
    let open = content.trim_end_matches('#');
    let content = match open {
        "" => "",
        open if open.ends_with([' ', '\t']) => open.trim_end(),
        _ => content,
    };
    Some((level, content))
}

/// The text GitLab shows for the heading text `raw`: a code span's text as it is; outside code
/// spans a link's target left out and no `_` at the edge of a word (emphasis).
fn shown_text(raw: &str) -> String {
    let outside = |part: &str| {
        let mut part = part.to_string();
        while let Some(at) = part.find("](") {
            let end = part[at..]
                .find(')')
                .map_or(part.len(), |close| at + close + 1);
            part.replace_range(at..end, "");
        }
        let chars: Vec<char> = part.chars().collect();
        let word = |at: Option<&char>| at.is_some_and(|c| c.is_alphanumeric());
        let kept = chars.iter().enumerate().filter(|&(at, c)| {
            let before = at.checked_sub(1).and_then(|before| chars.get(before));
            *c != '_' || (word(before) && word(chars.get(at + 1)))
        });
        kept.map(|(_, c)| *c).collect::<String>()
    };
    let mut shown = String::new();
    let mut at = 0;
    for (span, code) in code_spans(raw) {
        shown.push_str(&outside(&raw[at..span.start]));
        shown.push_str(&code);
        at = span.end;
    }
    shown.push_str(&outside(&raw[at..]));
    shown
}

/// The anchors GitLab gives the headings of the Markdown `text` (outside its fenced blocks): the
/// text shown (`shown_text`) in lower case, every character but letters, digits, blanks, `-` and
/// `_` removed, each blank a `-`; a heading whose anchor came before gets `-1`, `-2` and so on.
fn anchors(text: &str) -> BTreeSet<String> {
    let mut anchors = BTreeSet::new();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for (_, line) in prose_lines(text) {
        let Some((_, raw)) = heading(line) else {
            continue;
        };
        let lower = shown_text(raw).trim().to_lowercase();
        let kept = lower
            .chars()
            .filter(|&c| c.is_alphanumeric() || matches!(c, '-' | '_' | ' '));
        let anchor: String = kept.map(|c| if c == ' ' { '-' } else { c }).collect();
        let count = seen.entry(anchor.clone()).or_default();
        anchors.insert(match *count {
            0 => anchor,
            count => format!("{anchor}-{count}"),
        });
        *count += 1;
    }
    anchors
}

#[test]
fn anchors_take_gitlabs_form() {
    let of = |text: &str| anchors(text).into_iter().collect::<Vec<_>>();
    assert_eq!(
        of("## Settings and Local State\n"),
        ["settings-and-local-state"]
    );
    assert_eq!(
        of("## How a supply reaches the screen: the IPS3608\n"),
        ["how-a-supply-reaches-the-screen-the-ips3608"]
    );
    // GitLab's own examples: punctuation goes, blanks and dashes stay one by one, a repeated
    // heading gets a number.
    let text = "# This heading has spaces in it\n\
                ## This heading has 3.5 in it (and parentheses)\n\
                ## This heading has  multiple spaces and --- hyphens_and_underscores\n\
                ## This heading has spaces in it\n\
                ### This heading has spaces in it\n";
    let expected = [
        "this-heading-has--multiple-spaces-and-----hyphens_and_underscores",
        "this-heading-has-35-in-it-and-parentheses",
        "this-heading-has-spaces-in-it",
        "this-heading-has-spaces-in-it-1",
        "this-heading-has-spaces-in-it-2",
    ];
    assert_eq!(of(text), expected);
    // The text shown: a code span's text, a link's text, no emphasis, no closing `#`s.
    let text = "## The `snake_case` id ##\n\
                ### See [the manual](docs/manual/README.md)\n\
                #### An _important_ note\n";
    let expected = ["an-important-note", "see-the-manual", "the-snake_case-id"];
    assert_eq!(of(text), expected);
    // No heading: in a fence, without a blank after the `#`s, indented as code.
    let text = "```text\n# not a heading\n```\n#hashtag\n    # indented\n";
    assert!(of(text).is_empty(), "{:?}", of(text));
}

#[test]
fn backticked_paths_expand_groups_and_skip_patterns() {
    let text = "See `src/app/{mod,demo}.rs` and `profiles/<id>.toml`.\n";
    let expected = [(1, "src/app/mod.rs"), (1, "src/app/demo.rs")];
    let paths = backticked_paths(text);
    let paths: Vec<(usize, &str)> = paths.iter().map(|(n, p)| (*n, p.as_str())).collect();
    assert_eq!(paths, expected);

    let text = "`Cargo.toml`, `settings.toml`, `mod.rs`, `cargo test`\n\
                `src/**/AGENTS.md` and `docs/...`\n\
                \n\
                `src/devices/rigol/runtime.rs:9` and `build.rs`\n\
                ```bash\n\
                `src/fenced.rs`\n\
                ```\n\
                `scripts/screenshots.sh --verify docs/images`, `src/ui/{a, b}.rs`\n\
                a span over `two\n\
                docs/lines.md` lines\n";
    let expected = [
        (1, "Cargo.toml"),
        (4, "src/devices/rigol/runtime.rs"),
        (4, "build.rs"),
        (8, "scripts/screenshots.sh"),
        (8, "docs/images"),
        (8, "src/ui/a.rs"),
        (8, "src/ui/b.rs"),
        (9, "docs/lines.md"),
    ];
    let paths = backticked_paths(text);
    let paths: Vec<(usize, &str)> = paths.iter().map(|(n, p)| (*n, p.as_str())).collect();
    assert_eq!(paths, expected);
}

#[test]
fn markdown_links_are_the_links_outside_code() {
    let text = "A [link](a.md#b) and ![an image](images/x.png \"title\").\n\
                `[no](code.md)` and [text over\n\
                two lines](../b.md) and [angle](<c d.md>)\n\
                \n\
                ```\n\
                [no](fenced.md)\n\
                ```\n\
                [label]: https://example.com\n\
                [x]: docs/x.md\n";
    let expected = [
        (1, "a.md#b"),
        (1, "images/x.png"),
        (3, "../b.md"),
        (3, "c d.md"),
        (8, "https://example.com"),
        (9, "docs/x.md"),
    ];
    let links = markdown_links(text);
    let links: Vec<(usize, &str)> = links.iter().map(|(n, t)| (*n, t.as_str())).collect();
    assert_eq!(links, expected);
}

/// The paths `.gitignore` keeps out of git (its lines `/name` and `/name/`): the
/// maintainer's checkout has them, a clone and CI do not.
fn ignored_paths() -> Vec<PathBuf> {
    let text = read(".gitignore");
    let lines = text.lines().map(str::trim);
    let anchored = lines.filter_map(|line| line.strip_prefix('/'));
    let plain = anchored.filter(|line| !line.contains(['*', '?', '[', '!']));
    let paths: Vec<PathBuf> = plain
        .map(|line| PathBuf::from(line.trim_end_matches('/')))
        .collect();
    assert!(!paths.is_empty(), ".gitignore names no path");
    paths
}

/// `path` without `.` and with each `..` taking the part before it; `None` if it climbs above
/// its start or starts at a root.
fn normalized(path: &Path) -> Option<PathBuf> {
    let mut parts = Vec::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop()?;
            }
            Component::Normal(name) => parts.push(name),
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(parts.iter().collect())
}

/// Why the file or folder `relative` (from the checkout) is not there for a clone: it is ignored
/// by git, or no entry of its folder has its name, in the same case (a file system of the Mac
/// finds `Readme.md` for `README.md`, the pipeline does not); `None` if it is there.
fn not_there(relative: &Path, ignored: &[PathBuf]) -> Option<&'static str> {
    if ignored.iter().any(|path| relative.starts_with(path)) {
        return Some("is ignored by git, so a clone does not have it");
    }
    let mut folder = root().to_path_buf();
    for part in relative.components() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            return Some("does not exist");
        };
        let named = |entry: std::fs::DirEntry| entry.file_name() == part.as_os_str();
        if !entries.flatten().any(named) {
            return Some("does not exist");
        }
        folder.push(part);
    }
    None
}

#[test]
fn every_doc_link_resolves() {
    let files = tracked_markdown();
    assert!(!files.is_empty(), "no tracked Markdown was found");
    let ignored = ignored_paths();
    let mut links = 0;
    let mut wrong = Vec::new();
    for file in &files {
        let text = read(file);
        let folder = file.parent().unwrap_or(Path::new(""));
        for (line, target) in markdown_links(&text) {
            let web = ["http://", "https://", "mailto:"];
            if web.iter().any(|scheme| target.starts_with(scheme)) {
                continue;
            }
            links += 1;
            let at = format!("{}:{line}: ({target})", file.display());
            let (path, anchor) = match target.split_once('#') {
                Some((path, anchor)) => (path, Some(anchor)),
                None => (target.as_str(), None),
            };
            let resolved = match path {
                "" => Some(file.clone()),
                path => normalized(&folder.join(path)),
            };
            let Some(resolved) = resolved else {
                wrong.push(format!("{at} leads out of the checkout"));
                continue;
            };
            let shown = resolved.display();
            if let Some(why) = not_there(&resolved, &ignored) {
                wrong.push(format!("{at} {shown} {why}"));
                continue;
            }
            let Some(anchor) = anchor else {
                continue;
            };
            if !has_extension(&resolved, "md") {
                wrong.push(format!(
                    "{at} an anchor into {shown}, which is no Markdown file"
                ));
            } else if !anchors(&read(&resolved)).contains(anchor) {
                wrong.push(format!(
                    "{at} no heading of {shown} has the anchor #{anchor}"
                ));
            }
        }
    }
    assert!(
        links > 0,
        "the tracked Markdown links no file of the checkout"
    );
    assert!(
        wrong.is_empty(),
        "{} links of the docs lead nowhere; fix the doc:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn every_path_a_doc_names_exists() {
    let files = tracked_markdown();
    assert!(!files.is_empty(), "no tracked Markdown was found");
    let ignored = ignored_paths();
    let mut paths = 0;
    let mut wrong = Vec::new();
    for file in &files {
        for (line, path) in backticked_paths(&read(file)) {
            paths += 1;
            let why = match normalized(Path::new(&path)) {
                Some(relative) => not_there(&relative, &ignored),
                None => Some("leads out of the checkout"),
            };
            if let Some(why) = why {
                wrong.push(format!("{}:{line}: `{path}` {why}", file.display()));
            }
        }
    }
    assert!(paths > 0, "the tracked Markdown names no path in backticks");
    assert!(
        wrong.is_empty(),
        "{} paths the docs name are not in the checkout; fix the doc:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// The `##` sections of the page of a device that is not simulated, in this order; other sections
/// may stand between them.
const OUTLINE: [&str; 8] = [
    "Status",
    "What was tested",
    "Transport parameters",
    "Protocol",
    "Quirks and timing",
    "Limits",
    "Not supported or not confirmed",
    "Sources and licenses",
];

/// What is wrong with the outline of the device page `page`, of the text `text`, one line each
/// with the page and a line: a section of `OUTLINE` that is missing or out of order.
fn outline_problems(page: &str, text: &str) -> Vec<String> {
    let sections: Vec<(usize, &str)> = prose_lines(text)
        .into_iter()
        .filter_map(|(number, line)| match heading(line) {
            Some((2, name)) => Some((number, name)),
            _ => None,
        })
        .collect();
    let mut wrong = Vec::new();
    let mut next = 0;
    let mut previous: Option<(usize, &str)> = None;
    for name in OUTLINE {
        if let Some(at) = sections[next..].iter().position(|(_, of)| *of == name) {
            previous = Some(sections[next + at]);
            next += at + 1;
            continue;
        }
        let (line, after) = match previous {
            Some((line, before)) => (line, format!("`## {before}` (line {line})")),
            None => (1, "the start".to_string()),
        };
        match sections.iter().find(|(_, of)| *of == name) {
            Some((found, _)) => wrong.push(format!(
                "{page}:{found}: `## {name}` stands before {after}, not after it"
            )),
            None => wrong.push(format!("{page}:{line}: no `## {name}` after {after}")),
        }
    }
    wrong
}

#[test]
fn the_outline_check_finds_a_missing_or_moved_section() {
    let page = |sections: &[&str]| -> String {
        sections
            .iter()
            .map(|name| format!("## {name}\n\ntext\n\n"))
            .collect()
    };
    assert_eq!(
        outline_problems("p.md", &page(&OUTLINE)),
        Vec::<String>::new()
    );
    let mut more = OUTLINE.to_vec();
    more.insert(3, "Commands");
    assert_eq!(outline_problems("p.md", &page(&more)), Vec::<String>::new());

    let mut without = OUTLINE.to_vec();
    without.retain(|name| *name != "Limits");
    let expected = ["p.md:17: no `## Limits` after `## Quirks and timing` (line 17)"];
    assert_eq!(outline_problems("p.md", &page(&without)), expected);

    let mut swapped = OUTLINE.to_vec();
    swapped.swap(4, 5);
    let expected =
        ["p.md:17: `## Limits` stands before `## Quirks and timing` (line 21), not after it"];
    assert_eq!(outline_problems("p.md", &page(&swapped)), expected);
}

#[test]
fn every_device_page_has_the_outline() {
    let mut pages = files_in("docs/devices", false, |path| has_extension(path, "md"));
    pages.sort();
    let mut checked = 0;
    let mut wrong = Vec::new();
    for page in pages {
        let id = page.file_stem().unwrap_or_default().to_string_lossy();
        // A page without a device fails `every_device_has_its_doc_page_with_a_head_that_agrees`;
        // a simulated device has no protocol to write down.
        let Some(entry) = find(&id) else {
            continue;
        };
        if entry.status == Status::Simulated {
            continue;
        }
        checked += 1;
        wrong.extend(outline_problems(&page.display().to_string(), &read(&page)));
    }
    assert!(
        checked > 0,
        "no page of a device that is not simulated was found"
    );
    assert!(
        wrong.is_empty(),
        "device pages without the sections {OUTLINE:?}, in this order:\n{}",
        wrong.join("\n")
    );
}

/// The device folders named before a driver's folder had to be its id, with their ids.
const OLD_FOLDERS: [(&str, &str); 3] = [
    ("fnb58", "fnirsi-fnb58"),
    ("fnirsi", "fnirsi-ips3608"),
    ("rigol", "rigol-dho924s"),
];

/// The lines of `DRIVERS` in the text of `src/devices/mod.rs`, each with its number: those between
/// the line that starts `static DRIVERS` and the next `];`, blank and comment lines left out; with
/// the number of the line `static DRIVERS`.
fn driver_lines(text: &str) -> (usize, Vec<(usize, &str)>) {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines
        .iter()
        .position(|line| line.trim_start().starts_with("static DRIVERS"));
    let start = start.expect("src/devices/mod.rs has no `static DRIVERS`");
    let mut drivers = Vec::new();
    for (index, line) in lines.iter().enumerate().skip(start + 1) {
        let line = line.trim();
        if line == "];" {
            return (start + 1, drivers);
        }
        if !line.is_empty() && !line.starts_with("//") {
            drivers.push((index + 1, line));
        }
    }
    panic!("src/devices/mod.rs: `static DRIVERS` has no `];`");
}

/// What is wrong with `DRIVERS` in the text `text` of `src/devices/mod.rs`, against the device
/// folders `folders` (`device_folders`), one line each with the line: a line that is no
/// `<folder>::ENTRY,` of a folder, a line out of the order of the ids, a folder without its line.
fn driver_problems(text: &str, folders: &[(String, String)]) -> Vec<String> {
    const FILE: &str = "src/devices/mod.rs";
    let (start, lines) = driver_lines(text);
    assert!(!lines.is_empty(), "{FILE}: `DRIVERS` has no line");
    let mut wrong = Vec::new();
    let mut listed: Vec<(usize, &str, &str)> = Vec::new();
    for (number, line) in lines {
        let Some(folder) = line.strip_suffix("::ENTRY,") else {
            wrong.push(format!(
                "{FILE}:{number}: `{line}` is no line `<folder>::ENTRY,`"
            ));
            continue;
        };
        let Some((_, id)) = folders.iter().find(|(of, _)| of == folder) else {
            wrong.push(format!(
                "{FILE}:{number}: {folder} is no folder of src/devices/"
            ));
            continue;
        };
        if let Some(&(before, other, of)) = listed.last()
            && of >= id.as_str()
        {
            wrong.push(format!(
                "{FILE}:{number}: {folder}::ENTRY ({id}) after {other}::ENTRY ({of}, line \
                 {before}): `DRIVERS` goes in the order of the ids"
            ));
        }
        listed.push((number, folder, id));
    }
    for (folder, id) in folders {
        if !listed.iter().any(|(_, of, _)| of == folder) {
            wrong.push(format!(
                "{FILE}:{start}: `DRIVERS` has no line {folder}::ENTRY, for src/devices/{folder}/ \
                 ({id})"
            ));
        }
    }
    wrong
}

#[test]
fn the_driver_check_finds_a_line_out_of_order() {
    let folders = [("b_one", "b-one"), ("a", "z-last"), ("c", "c-two")];
    let folders: Vec<(String, String)> = folders
        .iter()
        .map(|(folder, id)| (folder.to_string(), id.to_string()))
        .collect();
    let text = "x\nstatic DRIVERS: &[DeviceEntry] = &[\n    b_one::ENTRY,\n    \
                c::ENTRY,\n    a::ENTRY,\n];\n";
    assert_eq!(driver_problems(text, &folders), Vec::<String>::new());

    let text = "static DRIVERS: &[DeviceEntry] = &[\n    c::ENTRY,\n    b_one::ENTRY,\n    \
                nope::ENTRY,\n    a::ENTRY\n];\n";
    let expected = [
        "src/devices/mod.rs:3: b_one::ENTRY (b-one) after c::ENTRY (c-two, line 2): `DRIVERS` \
         goes in the order of the ids",
        "src/devices/mod.rs:4: nope is no folder of src/devices/",
        "src/devices/mod.rs:5: `a::ENTRY` is no line `<folder>::ENTRY,`",
        "src/devices/mod.rs:1: `DRIVERS` has no line a::ENTRY, for src/devices/a/ (z-last)",
    ];
    assert_eq!(driver_problems(text, &folders), expected);
}

#[test]
fn the_drivers_are_listed_in_id_order_and_named_by_id() {
    // `devices()` sorts itself, so only the file's lines show the order a merge request adds.
    let folders = device_folders();
    assert!(!folders.is_empty(), "src/devices has no device folder");
    let mut wrong = driver_problems(&read("src/devices/mod.rs"), &folders);
    // A driver's folder is its id with `_` for `-`, so that a contributor has no name to choose
    // and the folder says which device it holds.
    for (folder, id) in &folders {
        let named = id.replace('-', "_");
        if *folder == named || OLD_FOLDERS.contains(&(folder.as_str(), id.as_str())) {
            continue;
        }
        let file = format!("src/devices/{folder}/mod.rs");
        let line = format!("id: \"{id}\",");
        let number = read(&file).lines().position(|of| of.trim() == line);
        wrong.push(format!(
            "{file}:{}: the folder {folder} has the id {id}: a driver's folder is its id with `_` \
             for `-`, src/devices/{named}/",
            number.map_or(1, |index| index + 1)
        ));
    }
    assert!(
        wrong.is_empty(),
        "the drivers' lines and folders:\n{}",
        wrong.join("\n")
    );
}

/// The reuse catalog: from a need to the piece of the tree that serves it.
const CATALOG: &str = "docs/contributing/reuse-catalog.md";

/// The byte offsets of `name` in `text` as a whole word: no letter, digit or `_` right before or
/// after it.
fn word_offsets<'a>(text: &'a str, name: &'a str) -> impl Iterator<Item = usize> + 'a {
    let joined = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    text.match_indices(name)
        .map(|(at, _)| at)
        .filter(move |&at| {
            !joined(text[..at].chars().next_back())
                && !joined(text[at + name.len()..].chars().next())
        })
}

/// Whether the Rust `text` defines `name`: after `fn`, `struct`, `enum`, `trait`, `type`,
/// `const`, `static` or `mod` and a blank, or as a field after `pub` or `pub(crate)` and a blank,
/// with a `:` right after it (`pub usb_ids:`). Never in a comment: a `//` before the name on its
/// line (`//`, `///`, `//!` or after code) makes it none.
fn defines(text: &str, name: &str) -> bool {
    const KEYWORDS: [&str; 8] = [
        "fn", "struct", "enum", "trait", "type", "const", "static", "mod",
    ];
    word_offsets(text, name).any(|at| {
        let before = &text[..at];
        let line = &before[before.rfind('\n').map_or(0, |end| end + 1)..];
        if line.contains("//") {
            return false;
        }
        let blank = before.ends_with([' ', '\t']);
        let before = before.trim_end_matches([' ', '\t']);
        let joined = |c: char| c.is_alphanumeric() || c == '_';
        let last = before
            .rsplit(|c: char| !joined(c))
            .next()
            .unwrap_or_default();
        let after = &text[at + name.len()..];
        let public = last == "pub" || before.ends_with("pub(crate)");
        let field = public && after.starts_with(':') && !after.starts_with("::");
        blank && (KEYWORDS.contains(&last) || field)
    })
}

/// Whether `part` is the name of a Rust item: letters, digits and `_`, not starting with a digit.
fn is_item_name(part: &str) -> bool {
    let joined = |c: char| c.is_ascii_alphanumeric() || c == '_';
    part.chars().all(joined) && part.starts_with(|c: char| !c.is_ascii_digit())
}

/// What is wrong with the tables of the reuse catalog `page`, of the text `text`, one line each
/// with its line, and how many rows were checked. A table has the columns `Item` and `File` and
/// may have `Example`; only a table whose first column is `Missing` names what the tree lacks
/// and is not checked. Each row names its items in backticks in `Item` (`Type::method`: each
/// part) and one file in backticks in `File`, which defines each of them (`defines`); `Example`
/// names one file in backticks that names one of the items. `source` gives the text of a file of
/// the checkout, `None` if it is not there.
fn catalog_problems(
    page: &str,
    text: &str,
    source: impl Fn(&str) -> Option<String>,
) -> (usize, Vec<String>) {
    let lines = prose_lines(text);
    let row = |line: &str| line.trim_start().starts_with('|');
    let separator = |line: &str| {
        let dashes = |cell: &&str| !cell.is_empty() && cell.chars().all(|c| matches!(c, '-' | ':'));
        row(line) && cells(line).iter().all(dashes)
    };
    let (mut rows, mut wrong) = (0, Vec::new());
    let mut index = 0;
    while index < lines.len() {
        let (number, line) = lines[index];
        index += 1;
        let Some(&(under, next)) = lines.get(index) else {
            break;
        };
        if !row(line) || under != number + 1 || !separator(next) {
            continue;
        }
        let header = cells(line);
        let mut body = Vec::new();
        index += 1;
        while let Some(&(at, line)) = lines.get(index)
            && row(line)
            && at == number + 2 + body.len()
        {
            body.push((at, line));
            index += 1;
        }
        if header.first() == Some(&"Missing") {
            continue;
        }
        let column = |name: &str| header.iter().position(|cell| *cell == name);
        let (Some(item), Some(file)) = (column("Item"), column("File")) else {
            wrong.push(format!(
                "{page}:{number}: a table without the columns Item and File"
            ));
            continue;
        };
        for (at, line) in body {
            rows += 1;
            let cells = cells(line);
            if cells.len() != header.len() {
                let (count, columns) = (cells.len(), header.len());
                wrong.push(format!(
                    "{page}:{at}: {count} cells, the header has {columns}"
                ));
                continue;
            }
            let items: Vec<String> = code_spans(cells[item])
                .into_iter()
                .map(|(_, code)| code)
                .collect();
            if items.is_empty() {
                wrong.push(format!("{page}:{at}: no item in backticks"));
                continue;
            }
            let one_file = |column: &str, cell: &str| -> Result<(String, String), String> {
                let paths = backticked_paths(cell);
                let [(_, path)] = paths.as_slice() else {
                    let count = paths.len();
                    return Err(format!(
                        "{page}:{at}: {count} files in backticks in {column}, not one"
                    ));
                };
                let missing = || format!("{page}:{at}: `{path}` does not exist");
                Ok((path.clone(), source(path).ok_or_else(missing)?))
            };
            let (path, code) = match one_file("File", cells[file]) {
                Ok(found) => found,
                Err(problem) => {
                    wrong.push(problem);
                    continue;
                }
            };
            let before = wrong.len();
            let mut names = Vec::new();
            for item in &items {
                let parts: Vec<&str> = item.trim_end_matches("()").split("::").collect();
                for part in &parts {
                    let of = match parts.len() {
                        1 => String::new(),
                        _ => format!(" of `{item}`"),
                    };
                    if !is_item_name(part) {
                        wrong.push(format!("{page}:{at}: `{item}` is no name of an item"));
                    } else if !defines(&code, part) {
                        wrong.push(format!("{page}:{at}: `{path}` defines no `{part}`{of}"));
                    }
                }
                names.extend(parts.last().copied());
            }
            // An example is checked for items that are where the row says.
            let Some(example) = column("Example").filter(|_| wrong.len() == before) else {
                continue;
            };
            let items = items.iter().map(|item| format!("`{item}`"));
            let items = items.collect::<Vec<_>>().join(", ");
            match one_file("Example", cells[example]) {
                Err(problem) => wrong.push(problem),
                Ok((shown, code)) => {
                    if !names
                        .iter()
                        .any(|name| word_offsets(&code, name).next().is_some())
                    {
                        wrong.push(format!(
                            "{page}:{at}: the example `{shown}` names none of {items}"
                        ));
                    }
                }
            }
        }
    }
    (rows, wrong)
}

#[test]
fn the_catalog_check_finds_what_a_row_names_wrongly() {
    let source = |path: &str| {
        let text = match path {
            "src/port.rs" => {
                "//! One struct per port.\npub fn open_port() {} // enum Gone\n\
                 /// A port, fn Old before.\npub struct Port {\n    pub usb_ids: u8,\n}\n\
                 impl Port {\n    pub(crate) fn send(&self) {}\n}\n"
            }
            "src/user.rs" => "fn user() {\n    open_port();\n    let usb_ids = 1;\n}\n",
            _ => return None,
        };
        Some(text.to_string())
    };
    let page = |rows: &[&str]| {
        format!(
            "# Catalog\n\n| Need | Item | File | Example |\n|---|---|---|---|\n{}\n\n\
             | Missing | What there is |\n|---|---|\n| USBTMC | `Nothing` |\n",
            rows.join("\n")
        )
    };
    let good = page(&[
        "| a port | `open_port`, `Port::send()` | `src/port.rs` | `user` in `src/user.rs` |",
        "| its ids | `usb_ids` | `src/port.rs` | `src/port.rs` |",
    ]);
    assert_eq!(catalog_problems("c.md", &good, source), (2, Vec::new()));

    let bad = page(&[
        "| a missing item | `close_port` | `src/port.rs` | `src/user.rs` |",
        "| a missing file | `open_port` | `src/gone.rs` | `src/user.rs` |",
        "| used there, defined elsewhere | `open_port` | `src/user.rs` | `src/user.rs` |",
        "| a local, no field | `usb_ids` | `src/user.rs` | `src/user.rs` |",
        "| no backticks | open_port | `src/port.rs` | `src/user.rs` |",
        "| a method of none | `Port::recv` | `src/port.rs` | `src/port.rs` |",
        "| an example without it | `Port` | `src/port.rs` | `src/user.rs` |",
        "| two files | `open_port` | `src/port.rs`, `src/user.rs` | `src/user.rs` |",
        "| a cell short | `open_port` | `src/port.rs` |",
        "| words in comments | `per`, `Gone`, `Old` | `src/port.rs` | `src/port.rs` |",
    ]);
    let expected = [
        "c.md:5: `src/port.rs` defines no `close_port`",
        "c.md:6: `src/gone.rs` does not exist",
        "c.md:7: `src/user.rs` defines no `open_port`",
        "c.md:8: `src/user.rs` defines no `usb_ids`",
        "c.md:9: no item in backticks",
        "c.md:10: `src/port.rs` defines no `recv` of `Port::recv`",
        "c.md:11: the example `src/user.rs` names none of `Port`",
        "c.md:12: 2 files in backticks in File, not one",
        "c.md:13: 3 cells, the header has 4",
        "c.md:14: `src/port.rs` defines no `per`",
        "c.md:14: `src/port.rs` defines no `Gone`",
        "c.md:14: `src/port.rs` defines no `Old`",
    ];
    let expected: Vec<String> = expected.map(String::from).to_vec();
    assert_eq!(catalog_problems("c.md", &bad, source), (10, expected));

    let other =
        "| Need | Piece | Where |\n|---|---|---|\n| a port | `open_port` | `src/port.rs` |\n";
    let expected = vec!["c.md:1: a table without the columns Item and File".to_string()];
    assert_eq!(catalog_problems("c.md", other, source), (0, expected));
}

#[test]
fn the_reuse_catalog_names_what_exists() {
    // An agent that the catalog does not lead to a piece writes a second one: each piece a row
    // names must be defined in the file the row gives, and its example must still use it.
    let ignored = ignored_paths();
    let source = |path: &str| {
        let relative = normalized(Path::new(path))?;
        if not_there(&relative, &ignored).is_some() {
            return None;
        }
        std::fs::read_to_string(root().join(relative)).ok()
    };
    let (rows, wrong) = catalog_problems(CATALOG, &read(CATALOG), source);
    assert!(rows > 0, "{CATALOG} has no row of a table to check");
    assert!(
        wrong.is_empty(),
        "{} problems in the rows of the reuse catalog; fix the row:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// The most lines of the guides an agent reads first: `AGENTS.md` and `docs/architecture.md`
/// each, and each `AGENTS.md` under `src/` (`NESTED_MOST_LINES`).
const MOST_LINES: [(&str, usize); 2] = [("AGENTS.md", 150), ("docs/architecture.md", 150)];

/// The most lines of each `AGENTS.md` under `src/`, the local rules of a folder.
const NESTED_MOST_LINES: usize = 60;

/// Every `AGENTS.md` under `src/`, as paths from the checkout, sorted.
fn nested_agent_guides() -> Vec<PathBuf> {
    let mut files = files_in("src", true, |path| path.ends_with("AGENTS.md"));
    files.sort();
    files
}

/// The guides of `docs/contributing/`, as paths from the checkout, sorted.
fn contributing_guides() -> Vec<PathBuf> {
    let mut files = files_in("docs/contributing", false, |path| has_extension(path, "md"));
    files.sort();
    files
}

#[test]
fn the_agent_guides_stay_short_and_link_every_guide() {
    // An agent reads `AGENTS.md` on every task and finds the rest through its links: it stays
    // short, and a guide it does not link is a guide the agent never opens.
    let nested = nested_agent_guides();
    assert!(!nested.is_empty(), "src/ has no AGENTS.md");
    let guides = contributing_guides();
    assert!(!guides.is_empty(), "docs/contributing/ has no guide");

    let mut wrong = Vec::new();
    let most = MOST_LINES.map(|(file, most)| (PathBuf::from(file), most));
    let nested_most = nested.iter().map(|file| (file.clone(), NESTED_MOST_LINES));
    for (file, most) in most.into_iter().chain(nested_most) {
        let lines = read(&file).lines().count();
        if lines > most {
            let (shown, first) = (file.display(), most + 1);
            wrong.push(format!("{shown}:{first}: {lines} lines, at most {most}"));
        }
    }

    // `AGENTS.md` stands in the checkout's folder: its links lead from there.
    let links = markdown_links(&read("AGENTS.md"));
    assert!(!links.is_empty(), "AGENTS.md has no link");
    let linked: BTreeSet<PathBuf> = links
        .iter()
        .filter_map(|(_, target)| {
            let path = target.split('#').next().unwrap_or_default();
            normalized(Path::new(path))
        })
        .collect();
    let more = ["docs/profiles.md", "docs/architecture.md"].map(PathBuf::from);
    for file in guides.iter().chain(&more).chain(&nested) {
        if !linked.contains(file) {
            wrong.push(format!("AGENTS.md: no link to {}", file.display()));
        }
    }
    assert!(
        wrong.is_empty(),
        "the guides an agent reads first, too long or not linked from AGENTS.md:\n{}",
        wrong.join("\n")
    );
}

/// The folders inside the checkout that the pipeline file `pipeline` (`.gitlab-ci.yml`) makes its
/// cargo home, as paths from the checkout: each `CARGO_HOME:` whose value, with a comment after a
/// blank cut off and its quotes stripped, starts with `$CI_PROJECT_DIR/` or `${CI_PROJECT_DIR}/`.
fn cargo_homes_in_the_checkout(pipeline: &str) -> Vec<PathBuf> {
    const PROJECT: [&str; 2] = ["$CI_PROJECT_DIR/", "${CI_PROJECT_DIR}/"];
    let mut homes = Vec::new();
    for line in pipeline.lines() {
        let Some(value) = line.trim().strip_prefix("CARGO_HOME:") else {
            continue;
        };
        let comment = value
            .char_indices()
            .find(|&(at, c)| c == '#' && value[..at].ends_with([' ', '\t']));
        let value = value[..comment.map_or(value.len(), |(at, _)| at)].trim();
        let value = ['"', '\''].iter().fold(value, |value, quote| {
            let inner = value
                .strip_prefix(*quote)
                .and_then(|v| v.strip_suffix(*quote));
            inner.unwrap_or(value)
        });
        if let Some(home) = PROJECT
            .iter()
            .find_map(|project| value.strip_prefix(project))
        {
            homes.push(PathBuf::from(home.trim_end_matches('/')));
        }
    }
    homes
}

#[test]
fn the_pipeline_cargo_home_is_read_in_every_form() {
    for form in [
        "  CARGO_HOME: $CI_PROJECT_DIR/.cargo-home",
        "  CARGO_HOME: $CI_PROJECT_DIR/.cargo-home/   # cached between jobs",
        "  CARGO_HOME: \"$CI_PROJECT_DIR/.cargo-home\"",
        "  CARGO_HOME: '${CI_PROJECT_DIR}/.cargo-home'\t# cached",
        "  CARGO_HOME: ${CI_PROJECT_DIR}/.cargo-home",
    ] {
        let text = format!("variables:\n{form}\n");
        let homes = cargo_homes_in_the_checkout(&text);
        assert_eq!(homes, [PathBuf::from(".cargo-home")], "{form}");
    }
    // Outside the checkout, commented out, or no cargo home: nothing to keep out.
    for text in [
        "  CARGO_HOME: /usr/local/cargo\n",
        "  # CARGO_HOME: $CI_PROJECT_DIR/.cargo-home\n",
        "stages:\n  - check\n",
        "",
    ] {
        assert!(cargo_homes_in_the_checkout(text).is_empty(), "{text}");
    }
}

#[test]
fn there_is_no_claude_md() {
    // Claude Code reads `AGENTS.md` only while the project has no file of that name, and a second
    // file of rules would split them. Any case: a Mac finds `claude.md` by the upper-case name.
    const NAME: &str = "CLAUDE.md";
    let ignored = ignored_paths();
    let skipped = |relative: &Path| {
        relative == Path::new(".git") || ignored.iter().any(|path| relative.starts_with(path))
    };
    // The pipeline keeps its cargo home in the checkout, with the sources of every dependency, and
    // a crate may ship a file of that name: `.gitignore` keeps it out of git and of this walk.
    // Without a pipeline file there is no such cargo home.
    let pipeline = match std::fs::read_to_string(root().join(".gitlab-ci.yml")) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => panic!(".gitlab-ci.yml: {e}"),
    };
    for home in cargo_homes_in_the_checkout(&pipeline) {
        assert!(
            skipped(&home),
            ".gitlab-ci.yml keeps CARGO_HOME in the checkout at {}, which .gitignore does not \
             name: add `/{}/` to .gitignore",
            home.display(),
            home.display()
        );
    }
    let mut folders = vec![PathBuf::new()];
    let mut files = 0;
    let mut wrong = Vec::new();
    while let Some(folder) = folders.pop() {
        let path = root().join(&folder);
        let entries = std::fs::read_dir(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
        for entry in entries {
            let entry = entry.unwrap();
            let relative = folder.join(entry.file_name());
            if skipped(&relative) {
                continue;
            }
            // `file_type` does not follow a link: a linked folder is not walked, and a link of
            // that name counts as the file.
            if entry.file_type().unwrap().is_dir() {
                folders.push(relative);
                continue;
            }
            files += 1;
            if entry
                .file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case(NAME)
            {
                wrong.push(relative.display().to_string());
            }
        }
    }
    assert!(files > 0, "no file of the checkout was found");
    wrong.sort();
    assert!(
        wrong.is_empty(),
        "the rules for agents are AGENTS.md; remove each {NAME}:\n{}",
        wrong.join("\n")
    );
}

/// Whether `line` starts the app in demo mode where it runs `cargo run`: it sets `BCP_DEMO=` to a
/// value that is not blank, in quotes or not. `DevOptions::parse` counts a blank value as unset,
/// so `BCP_DEMO=` and `BCP_DEMO=""` start a normal run.
fn starts_in_demo_mode(line: &str) -> bool {
    line.match_indices("BCP_DEMO=").any(|(at, mark)| {
        let rest = &line[at + mark.len()..];
        let value = match rest.chars().next() {
            Some(quote @ ('"' | '\'')) => rest[1..].split(quote).next(),
            _ => rest.split(|c: char| c.is_whitespace() || c == '`').next(),
        };
        value.is_some_and(|value| !value.trim().is_empty())
    })
}

/// Whether `line` runs the hardware tests: `cargo test` with `--ignored`, or with
/// `--include-ignored`, which runs them with all the others.
fn runs_hardware_tests(line: &str) -> bool {
    let flags = ["--ignored", "--include-ignored"];
    line.contains("cargo test") && flags.iter().any(|flag| line.contains(flag))
}

#[test]
fn the_agent_guides_show_no_normal_start_and_no_hardware_test() {
    // An agent runs what its guides show. A start without demo mode loads and saves the user's
    // settings and starts the instruments' workers; a hardware test drives an instrument. Those
    // commands stand in the manual and in `docs/profiles.md`, at the text that says what they
    // need, and the guides link them. Every line counts, those in code blocks too.
    let mut guides = vec![PathBuf::from("AGENTS.md")];
    guides.extend(nested_agent_guides());
    guides.extend(contributing_guides());
    assert!(
        guides.len() > 2,
        "no guide of an agent was found: {guides:?}"
    );
    let mut starts = 0;
    let mut wrong = Vec::new();
    for file in &guides {
        for (index, line) in read(file).lines().enumerate() {
            let at = format!("{}:{}", file.display(), index + 1);
            if line.contains("cargo run") {
                starts += 1;
                if !starts_in_demo_mode(line) {
                    wrong.push(format!(
                        "{at}: a start without `BCP_DEMO=` and a value: {}",
                        line.trim()
                    ));
                }
            }
            if runs_hardware_tests(line) {
                wrong.push(format!("{at}: a hardware test: {}", line.trim()));
            }
        }
    }
    assert!(
        starts > 0,
        "the guides of an agent show no `cargo run` at all"
    );
    assert!(
        wrong.is_empty(),
        "the guides of an agent show a command it must not run; link the manual instead:\n{}",
        wrong.join("\n")
    );
}

#[test]
fn a_demo_start_has_a_value_for_bcp_demo() {
    for line in [
        "BCP_DEMO=1 cargo run",
        "BCP_DEMO=mixed BCP_DEVICES=sim-psu cargo run",
        "  BCP_DEMO=1 BCP_DEVICES=<id> cargo run",
    ] {
        assert!(starts_in_demo_mode(line), "{line}");
    }
    for line in [
        "cargo run",
        "BCP_DEMO= cargo run",
        "BCP_DEMO=\"\" cargo run",
        "BCP_DEMO=' ' cargo run",
        "`BCP_DEMO=` and then cargo run",
        "BCP_DEVICES=sim-psu cargo run   # not BCP_DEMO=",
    ] {
        assert!(!starts_in_demo_mode(line), "{line}");
    }
    assert!(starts_in_demo_mode("BCP_DEMO=\"mixed\" cargo run"));
}

#[test]
fn a_hardware_test_runs_with_either_flag() {
    for line in [
        "cargo test fnb58_ -- --ignored --test-threads=1",
        "cargo test --locked -- --include-ignored",
    ] {
        assert!(runs_hardware_tests(line), "{line}");
    }
    for line in [
        "cargo test --locked",
        "Never run `--ignored` or `--include-ignored` without the instrument",
    ] {
        assert!(!runs_hardware_tests(line), "{line}");
    }
}
