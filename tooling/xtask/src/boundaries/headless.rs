use std::collections::{BTreeMap, BTreeSet};

use crate::members::{Role, role};

const DRAWS: [&str; 3] = ["gpui", "gpui_kit", "gpui-kit"];

fn draws(name: &str) -> bool {
    DRAWS.contains(&name) || matches!(role(name), Role::App | Role::Ui | Role::Page)
}

fn workspace_dependencies(metadata: &serde_json::Value) -> BTreeMap<String, Vec<String>> {
    let mut graph = BTreeMap::new();
    for package in metadata["packages"].as_array().into_iter().flatten() {
        let Some(name) = package["name"].as_str() else {
            continue;
        };
        let used = package["dependencies"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|dependency| dependency["kind"].is_null())
            .filter_map(|dependency| dependency["name"].as_str().map(String::from))
            .collect();
        graph.insert(name.to_string(), used);
    }
    graph
}

fn route_to_forbidden(graph: &BTreeMap<String, Vec<String>>, from: &str) -> Option<Vec<String>> {
    let mut seen = BTreeSet::new();
    let mut paths = vec![vec![from.to_string()]];
    while let Some(path) = paths.pop() {
        let Some(last) = path.last() else {
            continue;
        };
        if path.len() > 1 && (draws(last) || last == "kchess-service") {
            return Some(path);
        }
        if !seen.insert(last.clone()) {
            continue;
        }
        for next in graph.get(last).into_iter().flatten() {
            let mut longer = path.clone();
            longer.push(next.clone());
            paths.push(longer);
        }
    }
    None
}

fn headless_libraries_reaching_the_interface(metadata: &serde_json::Value) -> Vec<String> {
    let graph = workspace_dependencies(metadata);
    graph
        .keys()
        .filter(|name| role(name) == Role::Library)
        .filter_map(|name| route_to_forbidden(&graph, name))
        .map(|path| path.join(" → "))
        .collect()
}

#[test]
fn no_headless_library_reaches_the_interface_or_the_service() {
    let text = crate::util::output(
        "cargo",
        &["metadata", "--no-deps", "--format-version", "1", "--locked"],
    )
    .expect("cargo metadata");
    let metadata = serde_json::from_str(&text).expect("its JSON");
    let found = headless_libraries_reaching_the_interface(&metadata);
    assert!(
        found.is_empty(),
        "a headless library depends on GPUI, a page, the app or the service; move what it needs \
         into a library both can use (tooling/xtask/src/boundaries/headless.rs): {found:?}"
    );
}

#[cfg(test)]
mod tests {
    use super::headless_libraries_reaching_the_interface;

    fn package(name: &str, dependencies: &[(&str, Option<&str>)]) -> serde_json::Value {
        serde_json::json!({
            "name": name,
            "dependencies": dependencies
                .iter()
                .map(|(used, kind)| serde_json::json!({ "name": used, "kind": kind }))
                .collect::<Vec<_>>(),
        })
    }

    #[test]
    fn a_controller_that_reaches_gpui_through_another_library_fails() {
        let metadata = serde_json::json!({ "packages": [
            package("kchess-games", &[("kchess-domain", None), ("kchess-shim", None)]),
            package("kchess-shim", &[("gpui_kit", None)]),
            package("kchess-domain", &[]),
        ]});
        assert_eq!(
            headless_libraries_reaching_the_interface(&metadata),
            [
                "kchess-games → kchess-shim → gpui_kit",
                "kchess-shim → gpui_kit"
            ]
        );
    }

    #[test]
    fn a_library_naming_a_page_or_the_service_fails_and_a_test_only_use_does_not() {
        let metadata = serde_json::json!({ "packages": [
            package("kchess-domain", &[("kchess-page-local", None)]),
            package("kchess-contracts", &[("kchess-service", None)]),
            package("kchess-core", &[("kchess-ui-app", Some("dev"))]),
            package("kchess-page-local", &[("gpui_kit", None)]),
        ]});
        assert_eq!(
            headless_libraries_reaching_the_interface(&metadata),
            [
                "kchess-contracts → kchess-service",
                "kchess-domain → kchess-page-local"
            ]
        );
    }
}
