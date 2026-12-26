use std::collections::{BTreeMap, BTreeSet};

use crate::util::{Result, available, cargo_metadata, output, root, run, say};

const MANIFEST: &str = "crates/kchess-hack/Cargo.toml";
const CONFIG: &str = ".config/hakari.toml";
const DEPENDABOT: &str = ".github/dependabot.yml";
pub const FUZZ: &str = "fuzz/Cargo.toml";

pub fn reads(file: &str) -> bool {
    file == CONFIG || file == DEPENDABOT || crate::members::is_manifest(file)
}

const KEPT: &str = "update-types: [version-update:semver-major, version-update:semver-minor]";

fn platforms(config: &str) -> Vec<String> {
    config
        .lines()
        .skip_while(|line| !line.starts_with("platforms = ["))
        .skip(1)
        .take_while(|line| !line.starts_with(']'))
        .filter_map(|line| {
            line.trim()
                .trim_end_matches(',')
                .strip_prefix('"')?
                .strip_suffix('"')
        })
        .map(str::to_string)
        .collect()
}

pub fn check() -> Result {
    if available("cargo", &["hakari", "--version"]) {
        run("cargo", &["hakari", "generate", "--diff"])
            .and_then(|()| run("cargo", &["hakari", "manage-deps", "--dry-run"]))
            .map_err(|cause| {
                format!("{cause}\nThe hack is out of date: run `cargo xtask hack`.")
            })?;
    } else {
        say("cargo-hakari is not installed (`cargo install cargo-hakari`): CI checks the hack.");
    }
    let text = read(MANIFEST)?;
    let platforms = platforms(&read(CONFIG)?);
    if platforms.is_empty() {
        return Err(format!("{CONFIG} names no platforms."));
    }
    let members = crate::check::members()?;
    every_headless_package_ships(&members, &platforms)?;
    headless_packages_build_nothing_more(&text, &members, &platforms)?;
    for platform in &platforms {
        one_feature_set(platform)?;
    }
    let metadata = cargo_metadata(true)?;
    let source = |path: &str| std::fs::read_to_string(path).unwrap_or_default();
    if let unnamed @ [_, ..] = unnamed(&metadata, source).as_slice() {
        return Err(format!("{} {NAMED_HELP}", unnamed.join(", ")));
    }
    unkept(&hack_only(&metadata), &kept(&read(DEPENDABOT)?))
}

fn tree(selection: &[&str], platform: &str, edges: &str, format: &str) -> Result<String> {
    let mut args = vec!["tree", "--locked"];
    args.extend(selection);
    args.extend([
        "-e", edges, "--target", platform, "--prefix", "none", "-f", format,
    ]);
    output("cargo", &args)
}

fn every_headless_package_ships(members: &[String], platforms: &[String]) -> Result {
    let mut selection = Vec::new();
    for program in crate::members::shipped()
        .filter(|member| crate::members::role(member) == crate::members::Role::Program)
    {
        selection.extend(["-p", program]);
    }
    let mut shipped = BTreeSet::new();
    for platform in platforms {
        shipped.extend(packages(&tree(
            &selection,
            platform,
            "normal,build,dev",
            "{p}",
        )?));
    }
    if let unreached @ [_, ..] = unreached(members, &shipped).as_slice() {
        return Err(format!(
            "{} {} counted headless, but no program depends on {}: name {} role in `ROLES` \
             (tooling/xtask/src/members.rs), or the hack makes every headless package build {} \
             dependencies.",
            unreached.join(", "),
            if unreached.len() == 1 { "is" } else { "are" },
            if unreached.len() == 1 { "it" } else { "them" },
            if unreached.len() == 1 { "its" } else { "their" },
            if unreached.len() == 1 { "its" } else { "their" },
        ));
    }
    Ok(())
}

fn headless_packages_build_nothing_more(
    text: &str,
    members: &[String],
    platforms: &[String],
) -> Result {
    let mut selection = vec!["--prune", "kchess-hack"];
    for package in members
        .iter()
        .filter(|member| crate::members::headless(member))
    {
        selection.extend(["-p", package.as_str()]);
    }
    let mut headless = BTreeSet::new();
    for platform in platforms {
        headless.extend(packages(&tree(
            &selection,
            platform,
            "normal,build,dev",
            "{p}",
        )?));
    }
    if let extra @ [_, ..] = outside(&dependencies(text), &headless).as_slice() {
        return Err(format!(
            "The hack makes the headless packages build {}: add {} to `[final-excludes]` in \
             .config/hakari.toml and run `cargo hakari generate`.",
            extra.join(", "),
            if extra.len() == 1 { "it" } else { "them" }
        ));
    }
    Ok(())
}

fn one_feature_set(platform: &str) -> Result {
    let features = |selection: &[&str]| -> Result<BTreeMap<String, BTreeSet<String>>> {
        let edges = "normal,build,dev,no-proc-macro";
        Ok(feature_sets(&tree(
            selection,
            platform,
            edges,
            "{p} [{f}]",
        )?))
    };
    let app = features(&["-p", crate::members::APP])?;
    let rest = features(&["--workspace", "--exclude", crate::members::APP])?;
    if let differing @ [_, ..] = differing(&app, &rest).as_slice() {
        return Err(format!(
            "On {platform} the app builds {} with other features than the rest of the \
             workspace, so each build rebuilds it and every crate above it, GPUI's too: \
             enable only what the workspace's other packages do (see \
             `hack::one_feature_set_for_the_app_and_the_rest`).",
            differing.join("; ")
        ));
    }
    Ok(())
}

pub fn write() -> Result {
    if !available("cargo", &["hakari", "--version"]) {
        return Err("`cargo xtask hack` needs cargo-hakari: `cargo install cargo-hakari`.".into());
    }
    run("cargo", &["hakari", "generate"])?;
    run("cargo", &["hakari", "manage-deps", "--yes"])?;
    let config = read(DEPENDABOT)?;
    let held = hold(&config, &hack_only(&cargo_metadata(true)?))?;
    if held != config {
        std::fs::write(root().join(DEPENDABOT), held)
            .map_err(|cause| format!("{DEPENDABOT}: {cause}"))?;
        say(&format!(
            "{DEPENDABOT} holds the packages only the hack depends on."
        ));
    }
    run("cargo", &["update", "--workspace", "--manifest-path", FUZZ])?;
    check()
}

fn read(path: &str) -> Result<String> {
    std::fs::read_to_string(root().join(path)).map_err(|cause| format!("{path}: {cause}"))
}

const NAMED: &str = "use kchess_hack as _;";
const NAMED_HELP: &str = "depend on the hack (`cargo xtask hack`) without naming it: add \
                          `use kchess_hack as _;` to the root of its library or program.";

fn unnamed(metadata: &serde_json::Value, read: impl Fn(&str) -> String) -> Vec<String> {
    let packages = metadata["packages"].as_array().into_iter().flatten();
    packages
        .filter(|package| {
            let mut dependencies = package["dependencies"].as_array().into_iter().flatten();
            dependencies.any(|dependency| dependency["name"] == "kchess-hack")
        })
        .filter(|package| {
            let targets = package["targets"].as_array().into_iter().flatten();
            !targets
                .filter(|target| {
                    let mut kinds = target["kind"].as_array().into_iter().flatten();
                    kinds.any(|kind| kind == "lib" || kind == "bin")
                })
                .filter_map(|target| target["src_path"].as_str())
                .any(|root| read(root).lines().any(|line| line.trim() == NAMED))
        })
        .filter_map(|package| package["name"].as_str().map(str::to_string))
        .collect()
}

fn hack_only(metadata: &serde_json::Value) -> BTreeSet<String> {
    let (mut hack, mut real) = (BTreeSet::new(), BTreeSet::new());
    for package in metadata["packages"].as_array().into_iter().flatten() {
        let names = if package["name"] == "kchess-hack" {
            &mut hack
        } else {
            &mut real
        };
        let dependencies = package["dependencies"].as_array().into_iter().flatten();
        names.extend(dependencies.filter_map(|dependency| dependency["name"].as_str()));
    }
    hack.difference(&real)
        .map(|name| name.to_string())
        .collect()
}

fn kept(config: &str) -> BTreeSet<String> {
    let suffix = format!(", {KEPT} }}");
    config
        .lines()
        .filter_map(|line| {
            line.trim()
                .strip_prefix("- { dependency-name: ")?
                .strip_suffix(&suffix)
        })
        .map(str::to_string)
        .collect()
}

fn unkept(hack_only: &BTreeSet<String>, kept: &BTreeSet<String>) -> Result {
    let missing: Vec<_> = hack_only.difference(kept).collect();
    let stale: Vec<_> = kept.difference(hack_only).collect();
    if missing.is_empty() && stale.is_empty() {
        return Ok(());
    }
    let mut message = format!("{DEPENDABOT} must hold the packages only the hack depends on:");
    for name in missing {
        message.push_str(&format!(
            "\n  add `- {{ dependency-name: {name}, {KEPT} }}`"
        ));
    }
    for name in stale {
        message.push_str(&format!(
            "\n  remove {name}, which another package now depends on"
        ));
    }
    Err(message)
}

fn hold(config: &str, names: &BTreeSet<String>) -> Result<String> {
    let mut lines = Vec::new();
    let mut first = None;
    for line in config.lines() {
        let trimmed = line.trim_start();
        if kept(line).is_empty() {
            lines.push(line.to_string());
        } else if first.is_none() {
            first = Some((lines.len(), &line[..line.len() - trimmed.len()]));
        }
    }
    let Some((at, indent)) = first else {
        return Err(format!(
            "{DEPENDABOT} has no `- {{ dependency-name: <name>, {KEPT} }}` line to write the \
             hack's packages beside."
        ));
    };
    lines.splice(
        at..at,
        names
            .iter()
            .map(|name| format!("{indent}- {{ dependency-name: {name}, {KEPT} }}")),
    );
    let mut text = lines.join("\n");
    if config.ends_with('\n') {
        text.push('\n');
    }
    Ok(text)
}

fn packages(tree: &str) -> BTreeSet<String> {
    tree.lines()
        .filter_map(|line| line.split_whitespace().next())
        .map(str::to_string)
        .collect()
}

fn dependencies(manifest: &str) -> BTreeSet<String> {
    manifest
        .lines()
        .skip_while(|line| !line.starts_with("### BEGIN HAKARI SECTION"))
        .take_while(|line| !line.starts_with("### END HAKARI SECTION"))
        .filter_map(|line| {
            let (key, value) = line.split_once(" = ")?;
            let renamed = value
                .split_once("package = \"")
                .and_then(|(_, rest)| rest.split_once('"'))
                .map(|(name, _)| name);
            Some(renamed.unwrap_or(key.trim()).to_string())
        })
        .collect()
}

fn outside(hack: &BTreeSet<String>, headless: &BTreeSet<String>) -> Vec<String> {
    hack.difference(headless).cloned().collect()
}

fn unreached(members: &[String], shipped: &BTreeSet<String>) -> Vec<String> {
    members
        .iter()
        .filter(|member| crate::members::headless(member) && !shipped.contains(*member))
        .cloned()
        .collect()
}

fn feature_sets(tree: &str) -> BTreeMap<String, BTreeSet<String>> {
    let mut sets = BTreeMap::<String, BTreeSet<String>>::new();
    for line in tree.lines() {
        let Some((package, rest)) = line.split_once(" [") else {
            continue;
        };
        let Some((features, _)) = rest.split_once(']') else {
            continue;
        };
        let package = package.split(" (").next().unwrap_or(package).trim();
        sets.entry(package.to_string()).or_default().extend(
            features
                .split(',')
                .filter(|feature| !feature.is_empty())
                .map(str::to_string),
        );
    }
    sets
}

fn differing(
    app: &BTreeMap<String, BTreeSet<String>>,
    rest: &BTreeMap<String, BTreeSet<String>>,
) -> Vec<String> {
    let workspace = |package: &str| package.starts_with("kchess-") || package.starts_with("xtask ");
    app.iter()
        .filter(|(package, _)| !workspace(package))
        .filter_map(|(package, features)| {
            let other = rest.get(package)?;
            (features != other).then(|| {
                let only = |a: &BTreeSet<String>, b: &BTreeSet<String>| {
                    a.difference(b).cloned().collect::<Vec<_>>().join(", ")
                };
                format!(
                    "{package} (the app only: [{}]; the rest only: [{}])",
                    only(features, other),
                    only(other, features)
                )
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_feature_set_for_the_app_and_the_rest() {
        let app = feature_sets(
            "windows v0.62.2 [Win32_Foundation,Win32_Storage_EnhancedStorage]\n\
             kchess-ui v2026.11.7 (/repo/crates/kchess-ui) [test-support]\n\
             tokio v1.54.1 [rt]\n",
        );
        let rest = feature_sets(
            "windows v0.62.2 [Win32_Foundation]\n\
             kchess-ui v2026.11.7 (/repo/crates/kchess-ui) []\n\
             tokio v1.54.1 [rt]\n\
             yaml-rust2 v0.13.0 [default]\n",
        );
        assert_eq!(
            differing(&app, &rest),
            ["windows v0.62.2 (the app only: [Win32_Storage_EnhancedStorage]; the rest only: [])"]
        );
        assert!(differing(&rest, &rest).is_empty());
    }
}
