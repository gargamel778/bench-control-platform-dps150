//! Test only: the guard rails of the device list. What a contributor must not get wrong when
//! adding a device fails here instead of waiting for a review: the ids, the doc pages and their
//! heads, the README rows, the profile reference, the names the shell may not mention, the
//! imports between the layers and of each device page, egui below the interface, the contract
//! checks of every supply and the lines that cite an internal plan. Each scan asserts that what it
//! looks for is not empty, so that a broken source of names or paths cannot let it pass.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::devices::{DeviceEntry, Kind, STARTER, Source, SupplyEntry, devices, find};
use crate::kinds::supply::profile::tests::ACME_PS6010;
use crate::kinds::supply::{MAX_SLOTS, ParamKind, SupplyField, SupplyInfo};
use crate::ui::console::testing::{TEST_BARE, supply_entry, supply_ids};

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
fn every_starter_device_has_its_readme_row() {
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
    let mut wrong = Vec::new();
    for id in STARTER {
        let entry = find(id).unwrap_or_else(|| panic!("{id} of STARTER is not in the list"));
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
    // The pages of the scope and the meter take the list's own items and their device's model;
    // their instrument (`instrument.rs` or `instrument/`) also its worker and its demo data. The
    // supply page serves every supply: the list's own items only. Above the test modules.
    let pages = [
        ("src/ui/console/scope", Some(own(Kind::is_scope, "scope"))),
        ("src/ui/console/meter", Some(own(Kind::is_meter, "meter"))),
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
        // Each page takes `DeviceEntry` from the list, the scope's and the meter's their model and
        // their instrument their worker: a scan that finds none of them could not find another.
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
    // The pages of the scope and the meter draw their own device, and the bench of the tests may
    // name any; every other file of the interface takes only the list's own items, no device's
    // code (`device_code`) and no way to all of them (`crate::devices` itself or `*` of it).
    const OWN: [&str; 3] = [
        "src/ui/console/scope",
        "src/ui/console/meter",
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

/// What is wrong with the supply `supply` of the id `id`, one line each: its slots against the
/// page's tiles, the fields it lacks, its connection parameters, and its demo against its
/// `SupplyInfo` (the presets against its slots, a trip state without trips, the rows' values).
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
/// or `docs/research/`: the owner's checkout has them, clones and CI do not.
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
