#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::util::root;

    const KEPT: [(&str, &str, &str); 0] = [];

    fn members(manifest: &str) -> Vec<String> {
        manifest
            .lines()
            .find(|line| line.starts_with("members = ["))
            .map(|line| {
                line.split('"')
                    .skip(1)
                    .step_by(2)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }

    fn dependencies(manifest: &str) -> Vec<String> {
        let mut listed = Vec::new();
        let mut in_section = false;
        for line in manifest.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                in_section = line.ends_with("dependencies]");
                continue;
            }
            if !in_section || line.starts_with('#') || line.is_empty() {
                continue;
            }
            let Some((key, _)) = line.split_once('=') else {
                continue;
            };
            let name = key.trim().trim_end_matches(".workspace").trim();
            if !name.is_empty() {
                listed.push(name.to_string());
            }
        }
        listed
    }

    fn names_as_first_segment(text: &str, ident: &str) -> bool {
        let bytes = text.as_bytes();
        let mut from = 0;
        while let Some(found) = text[from..].find(ident) {
            let start = from + found;
            let end = start + ident.len();
            from = end;
            let before = start.checked_sub(1).map(|at| bytes[at]);
            if before
                .is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b':')
            {
                continue;
            }
            let after = &text[end..];
            if after.starts_with("::") {
                return true;
            }
            let lead = text[..start].trim_end();
            if (lead.ends_with("use") || lead.ends_with("extern crate"))
                && after.starts_with([';', ' ', ':'])
            {
                return true;
            }
        }
        false
    }

    fn sources(dir: &Path, into: &mut String) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path.file_name().is_some_and(|name| name != "target") {
                    sources(&path, into);
                }
            } else if path.extension().is_some_and(|extension| extension == "rs")
                && let Ok(text) = std::fs::read_to_string(&path)
            {
                into.push_str(&text);
                into.push('\n');
            }
        }
    }

    fn by_path(manifest: &str) -> Vec<String> {
        manifest
            .lines()
            .map(str::trim)
            .filter(|line| line.starts_with("kchess-") && !line.starts_with("kchess-hack"))
            .filter(|line| line.contains("path"))
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn members_name_workspace_crates_through_the_workspace() {
        let root = root();
        let manifest = std::fs::read_to_string(root.join("Cargo.toml")).expect("the root manifest");
        let mut found = Vec::new();
        for member in members(&manifest) {
            let text = std::fs::read_to_string(root.join(&member).join("Cargo.toml"))
                .expect("a member's manifest");
            for line in by_path(&text) {
                found.push(format!(
                    "{member}/Cargo.toml: `{line}`: write `<crate>.workspace = true` and add its \
                     path to the root Cargo.toml's [workspace.dependencies]"
                ));
            }
        }
        assert!(found.is_empty(), "{}", found.join("\n"));
    }

    #[test]
    fn every_dependency_is_named_in_its_members_rust() {
        let root = root();
        let workspace =
            std::fs::read_to_string(root.join("Cargo.toml")).expect("the root manifest");
        let mut unused = Vec::new();
        for member in members(&workspace) {
            let dir = root.join(&member);
            let manifest =
                std::fs::read_to_string(dir.join("Cargo.toml")).expect("a member's manifest");
            if member == "crates/kchess-hack" {
                continue;
            }
            let mut text = String::new();
            sources(&dir, &mut text);
            for dependency in dependencies(&manifest) {
                let ident = dependency.replace('-', "_");
                let kept = KEPT
                    .iter()
                    .any(|(kept_in, name, _)| *kept_in == member && *name == dependency);
                if dependency != "kchess-hack" && !kept && !names_as_first_segment(&text, &ident) {
                    unused.push(format!("{member}: {dependency}"));
                }
            }
        }
        assert!(
            unused.is_empty(),
            "dependencies named nowhere in their member's Rust (remove them, or keep one in \
             `KEPT` with why): {unused:?}"
        );
    }

    fn outside_paths(member: &Path, dir: &Path, text: &str) -> Vec<String> {
        let mut found = Vec::new();
        for line in text.lines() {
            let Some(rest) = line.trim().strip_prefix("#[path = \"") else {
                continue;
            };
            let Some((named, _)) = rest.split_once('"') else {
                continue;
            };
            let mut at = dir.to_path_buf();
            for part in named.split('/') {
                match part {
                    ".." => {
                        at.pop();
                    }
                    "." | "" => {}
                    part => at.push(part),
                }
            }
            if !at.starts_with(member) {
                found.push(named.to_string());
            }
        }
        found
    }

    fn includes_outside(member: &Path, dir: &Path, into: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path.file_name().is_some_and(|name| name != "target") {
                    includes_outside(member, &path, into);
                }
            } else if path.extension().is_some_and(|extension| extension == "rs")
                && let Ok(text) = std::fs::read_to_string(&path)
            {
                for named in outside_paths(member, dir, &text) {
                    into.push(format!("{}: {named}", path.display()));
                }
            }
        }
    }

    #[test]
    fn no_member_includes_another_members_files() {
        let root = root();
        let workspace =
            std::fs::read_to_string(root.join("Cargo.toml")).expect("the root manifest");
        let mut found = Vec::new();
        for member in members(&workspace) {
            let dir = root.join(&member);
            includes_outside(&dir, &dir, &mut found);
        }
        assert!(
            found.is_empty(),
            "a member includes another's file by `#[path]`; share it through a crate \
             (`kchess-core-testkit` for the core's tests): {found:?}"
        );
    }

    fn test_support_built(metadata: &serde_json::Value) -> Vec<String> {
        let mut found = Vec::new();
        for package in metadata["packages"].as_array().into_iter().flatten() {
            let name = package["name"].as_str().unwrap_or_default();
            for listed in package["dependencies"].as_array().into_iter().flatten() {
                let dependency = listed["name"].as_str().unwrap_or_default();
                if listed["kind"] != "dev"
                    && crate::members::test_support().any(|helper| helper == dependency)
                {
                    found.push(format!("{name} → {dependency}"));
                }
            }
        }
        found
    }

    #[test]
    fn the_tests_helpers_are_only_dev_dependencies() {
        let text = crate::util::output(
            "cargo",
            &["metadata", "--no-deps", "--format-version", "1", "--locked"],
        )
        .expect("cargo metadata");
        let metadata: serde_json::Value = serde_json::from_str(&text).expect("its JSON");
        let found = test_support_built(&metadata);
        assert!(
            found.is_empty(),
            "a test helper crate is a normal or build dependency; name it under \
             [dev-dependencies]: {found:?}"
        );
    }

    fn features_turned_on(table: &serde_json::Value, features: &[String]) -> Vec<String> {
        let mut on: Vec<String> = features.to_vec();
        let mut next = 0;
        while next < on.len() {
            for entry in table[&on[next]].as_array().into_iter().flatten() {
                if let Some(feature) = entry.as_str()
                    && !feature.contains(['/', ':'])
                    && !on.iter().any(|known| known == feature)
                {
                    on.push(feature.to_string());
                }
            }
            next += 1;
        }
        on
    }

    #[test]
    fn a_members_tests_turn_on_what_its_test_support_does() {
        let text = crate::util::output(
            "cargo",
            &["metadata", "--no-deps", "--format-version", "1", "--locked"],
        )
        .expect("cargo metadata");
        let metadata: serde_json::Value = serde_json::from_str(&text).expect("its JSON");
        let packages = metadata["packages"].as_array().expect("its packages");
        let table = |name: &str| {
            packages
                .iter()
                .find(|package| package["name"] == name)
                .map(|package| package["features"].clone())
        };
        let mut missing = Vec::new();
        for package in packages {
            let name = package["name"].as_str().expect("a name");
            let wanted = package["features"]["test-support"]
                .as_array()
                .into_iter()
                .flatten();
            for entry in wanted.filter_map(|entry| entry.as_str()) {
                let Some((dependency, feature)) = entry.split_once('/') else {
                    continue;
                };
                let dependency = dependency.trim_end_matches('?');
                let Some(features) = table(dependency) else {
                    continue;
                };
                let mut asked = Vec::new();
                for listed in package["dependencies"].as_array().into_iter().flatten() {
                    let named = listed["rename"].as_str().or(listed["name"].as_str());
                    let built = listed["kind"].is_null() || listed["kind"] == "dev";
                    if named == Some(dependency) && built {
                        if listed["uses_default_features"] == true {
                            asked.push("default".to_string());
                        }
                        asked.extend(
                            listed["features"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(|feature| feature.as_str())
                                .map(str::to_string),
                        );
                    }
                }
                if !features_turned_on(&features, &asked)
                    .iter()
                    .any(|on| on == feature)
                {
                    missing.push(format!("{name}: {dependency}/{feature}"));
                }
            }
        }
        assert!(
            missing.is_empty(),
            "a member's tests build its test-support code without what that code calls: turn \
             these on in its [dev-dependencies]: {missing:?}"
        );
    }
}
