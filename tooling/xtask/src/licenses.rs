use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::Value;

use crate::util::{Result, output, root, say};

use crate::members::{self, Role};

fn metadata(no_deps: bool) -> Result<Value> {
    let mut args = vec!["metadata", "--format-version", "1", "--locked"];
    if no_deps {
        args.push("--no-deps");
    }
    let text = output("cargo", &args)?;
    serde_json::from_str(&text).map_err(|cause| format!("cargo metadata: {cause}"))
}

fn mentions_as_word(notices: &str, name: &str) -> bool {
    let lower = notices.to_lowercase();
    let name = name.to_lowercase();
    let word = |byte: Option<u8>| {
        byte.is_some_and(|b| {
            b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'@' || b == b'/'
        })
    };
    let bytes = lower.as_bytes();
    let mut from = 0;
    while let Some(found) = lower[from..].find(&name) {
        let start = from + found;
        let end = start + name.len();
        if !word(start.checked_sub(1).map(|at| bytes[at])) && !word(bytes.get(end).copied()) {
            return true;
        }
        from = start + 1;
    }
    false
}

fn shipped_direct_dependencies(metadata: &Value) -> BTreeSet<String> {
    let packages: BTreeMap<&str, &Value> = metadata["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|package| Some((package["name"].as_str()?, package)))
        .collect();
    let mut seen = BTreeSet::new();
    let mut queue: Vec<&str> = members::shipped().collect();
    let mut dependencies = BTreeSet::new();
    while let Some(name) = queue.pop() {
        if members::role(name) == Role::Hack || !seen.insert(name) {
            continue;
        }
        let Some(package) = packages.get(name) else {
            continue;
        };
        for dependency in package["dependencies"].as_array().into_iter().flatten() {
            if !dependency["kind"].is_null() {
                continue;
            }
            let dependency_name = dependency["name"].as_str().unwrap_or_default();
            if dependency["path"].is_null() {
                dependencies.insert(dependency_name.to_string());
            } else {
                queue.push(dependency_name);
            }
        }
    }
    dependencies
}

const NOTICES: &str = "THIRD_PARTY_NOTICES.md";

pub fn reads(file: &str) -> bool {
    file == NOTICES || crate::members::is_manifest(file)
}

pub fn check_notices() -> Result {
    let notices = std::fs::read_to_string(root().join(NOTICES))
        .map_err(|cause| format!("Cannot read {NOTICES}: {cause}"))?;
    let dependencies = shipped_direct_dependencies(&metadata(true)?);
    let missing: Vec<&String> = dependencies
        .iter()
        .filter(|name| !mentions_as_word(&notices, name))
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "THIRD_PARTY_NOTICES.md is missing entries for: {}. Add each shipped dependency with its license and what it is used for.",
            missing
                .iter()
                .map(|name| name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    let shipped = metadata(false)?;
    for package in shipped_crates(&shipped) {
        license_text(package)?;
    }
    say(&format!(
        "All {} runtime dependencies are attributed.",
        dependencies.len()
    ));
    Ok(())
}

const MIT: &str =
    "Permission is hereby granted, free of charge, to any person obtaining a copy of this
software and associated documentation files (the \"Software\"), to deal in the Software
without restriction, including without limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons
to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or
substantial portions of the Software.

THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED,
INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR
PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE
FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.";

fn offers(license: &str, id: &str) -> bool {
    license
        .split(" OR ")
        .flat_map(|choice| choice.split('/'))
        .any(|choice| choice.trim_matches(['(', ')', ' ']) == id)
}

fn license_text(package: &Value) -> Result<String> {
    let manifest = package["manifest_path"].as_str().unwrap_or_default();
    let dir = Path::new(manifest).parent().unwrap_or(Path::new("."));
    let mut files: Vec<String> = std::fs::read_dir(dir)
        .map_err(|cause| cause.to_string())?
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .filter(|name| {
            let upper = name.to_uppercase();
            upper.starts_with("LICENSE")
                || upper.starts_with("LICENCE")
                || upper.starts_with("COPYING")
                || upper.starts_with("NOTICE")
        })
        .collect();
    files.sort();
    if !files.is_empty() {
        let mut text = String::new();
        for name in files {
            let body = std::fs::read_to_string(dir.join(&name)).unwrap_or_default();
            text.push_str(&format!("--- {name} ---\n{}\n\n", body.trim()));
        }
        return Ok(text);
    }
    let license = package["license"].as_str().unwrap_or_default();
    let name = package["name"].as_str().unwrap_or_default();
    if license.contains("GPL-3.0") {
        let gpl =
            std::fs::read_to_string(root().join("LICENSE")).map_err(|cause| cause.to_string())?;
        return Ok(format!(
            "--- GPL-3.0 (the same license as KChess) ---\n{}\n",
            gpl.trim()
        ));
    }
    if offers(license, "MIT") {
        let authors: Vec<&str> = package["authors"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let holders = if authors.is_empty() {
            format!("the {name} authors")
        } else {
            authors.join(", ")
        };
        return Ok(format!("--- MIT ---\nCopyright (c) {holders}\n\n{MIT}\n"));
    }
    for (id, text) in [
        ("Apache-2.0", include_str!("../licenses/Apache-2.0.txt")),
        ("MPL-2.0", include_str!("../licenses/MPL-2.0.txt")),
        ("BSD-3-Clause", include_str!("../licenses/BSD-3-Clause.txt")),
        ("ISC", include_str!("../licenses/ISC.txt")),
        ("Zlib", include_str!("../licenses/Zlib.txt")),
        ("BSL-1.0", include_str!("../licenses/BSL-1.0.txt")),
        ("Unicode-3.0", include_str!("../licenses/Unicode-3.0.txt")),
        ("CC0-1.0", include_str!("../licenses/CC0-1.0.txt")),
        ("Unlicense", include_str!("../licenses/Unlicense.txt")),
    ] {
        if offers(license, id) {
            return Ok(format!("--- {id} ---\n{}\n", text.trim()));
        }
    }
    Err(format!(
        "{name} {} ships no license file for {license}.",
        package["version"].as_str().unwrap_or_default()
    ))
}

fn is_third_party(package: &Value) -> bool {
    !package["source"].is_null()
}

fn shipped_crates(metadata: &Value) -> Vec<&Value> {
    let packages: BTreeMap<&str, &Value> = metadata["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|package| Some((package["id"].as_str()?, package)))
        .collect();
    let nodes: BTreeMap<&str, &Value> = metadata["resolve"]["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|node| Some((node["id"].as_str()?, node)))
        .collect();
    let mut seen = BTreeSet::new();
    let mut queue: Vec<&str> = packages
        .iter()
        .filter(|(_, package)| {
            members::shipped().any(|name| package["name"].as_str() == Some(name))
        })
        .map(|(id, _)| *id)
        .collect();
    while let Some(id) = queue.pop() {
        if !seen.insert(id) {
            continue;
        }
        for dep in nodes
            .get(id)
            .and_then(|node| node["deps"].as_array())
            .into_iter()
            .flatten()
        {
            let runtime = dep["dep_kinds"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|kind| kind["kind"].is_null());
            let Some(target) = dep["pkg"].as_str() else {
                continue;
            };
            let proc_macro = packages.get(target).is_some_and(|package| {
                package["targets"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|t| {
                        t["kind"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .any(|kind| kind == "proc-macro")
                    })
            });
            let hack = packages.get(target).is_some_and(|package| {
                members::role(package["name"].as_str().unwrap_or_default()) == Role::Hack
            });
            if runtime && !proc_macro && !hack {
                queue.push(target);
            }
        }
    }
    let mut crates: Vec<&Value> = seen
        .iter()
        .filter_map(|id| packages.get(id).copied())
        .filter(|package| is_third_party(package))
        .collect();
    crates.sort_by_key(|package| {
        (
            package["name"].as_str().unwrap_or_default().to_string(),
            package["version"].as_str().unwrap_or_default().to_string(),
        )
    });
    crates
}

pub fn write(path: &Path) -> Result {
    let metadata = metadata(false)?;
    let crates = shipped_crates(&metadata);
    let mut texts: Vec<(String, Vec<String>)> = Vec::new();
    for package in &crates {
        let text = license_text(package)?;
        let label = format!(
            "{} {}",
            package["name"].as_str().unwrap_or_default(),
            package["version"].as_str().unwrap_or_default()
        );
        match texts.iter_mut().find(|(known, _)| *known == text) {
            Some((_, names)) => names.push(label),
            None => texts.push((text, vec![label])),
        }
    }
    let index: Vec<String> = crates
        .iter()
        .map(|package| {
            format!(
                "- {} {} ({}) {}",
                package["name"].as_str().unwrap_or_default(),
                package["version"].as_str().unwrap_or_default(),
                package["license"].as_str().unwrap_or_default(),
                package["repository"].as_str().unwrap_or_default()
            )
            .trim_end()
            .to_string()
        })
        .collect();
    let rule = "=".repeat(78);
    let sections: Vec<String> = texts
        .iter()
        .map(|(text, names)| format!("{rule}\nApplies to: {}\n{rule}\n\n{text}", names.join(", ")))
        .collect();
    let body = format!(
        "Rust crates compiled into KChess, its core service, its command line and its speech helper:\n\n{}\n\n{}",
        index.join("\n"),
        sections.join("\n")
    );
    let asset_notices = include_str!("../../../apps/gpui/assets/ATTRIBUTION.md");
    let lichess_license = include_str!("../../../apps/gpui/assets/LICHESS-AGPL-3.0.txt");
    let body = format!(
        "{body}\n\n{rule}\nBundled asset notices\n{rule}\n\n{asset_notices}\n\n{rule}\nGNU AGPL for Lichess assets\n{rule}\n\n{lichess_license}"
    );
    std::fs::write(path, body).map_err(|cause| cause.to_string())?;
    say(&format!(
        "Collected licenses for {} Rust crates.",
        crates.len()
    ));
    Ok(())
}
