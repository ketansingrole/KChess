const HOOKS: [&str; 2] = ["test-support", "real-core"];

fn shipped_dependencies_turning_on_test_hooks(metadata: &serde_json::Value) -> Vec<String> {
    let mut found = Vec::new();
    for package in metadata["packages"].as_array().into_iter().flatten() {
        let name = package["name"].as_str().unwrap_or_default();
        if matches!(
            crate::members::role(name),
            crate::members::Role::TestSupport | crate::members::Role::Tooling
        ) {
            continue;
        }
        for dependency in package["dependencies"].as_array().into_iter().flatten() {
            if !dependency["kind"].is_null() {
                continue;
            }
            let used = dependency["name"].as_str().unwrap_or_default();
            for feature in dependency["features"].as_array().into_iter().flatten() {
                if let Some(feature) = feature.as_str().filter(|feature| HOOKS.contains(feature)) {
                    found.push(format!("{name} → {used}/{feature}"));
                }
            }
        }
    }
    found.sort();
    found
}

#[test]
fn no_shipped_dependency_turns_on_a_test_hook() {
    let text = crate::util::output(
        "cargo",
        &["metadata", "--no-deps", "--format-version", "1", "--locked"],
    )
    .expect("cargo metadata");
    let metadata = serde_json::from_str(&text).expect("its JSON");
    let found = shipped_dependencies_turning_on_test_hooks(&metadata);
    assert!(
        found.is_empty(),
        "a [dependencies] entry turns on a test hook, so it ships; move it to \
         [dev-dependencies] or behind the member's own `test-support` feature \
         (tooling/xtask/src/boundaries/test_hooks.rs): {found:?}"
    );
}

#[test]
fn a_shipped_dependency_with_a_test_hook_fails_and_a_dev_dependency_does_not() {
    let metadata = serde_json::json!({ "packages": [
        { "name": "kchess-page-local", "dependencies": [
            { "name": "kchess-ui-board", "kind": null, "features": ["test-support"] },
            { "name": "kchess-ui-app", "kind": "dev", "features": ["test-support"] },
            { "name": "kchess-ui-data", "kind": null, "features": ["lists"] },
        ]},
        { "name": "kchess-core-testkit", "dependencies": [
            { "name": "kchess-core-base", "kind": null, "features": ["test-support"] },
        ]},
    ]});
    assert_eq!(
        shipped_dependencies_turning_on_test_hooks(&metadata),
        ["kchess-page-local → kchess-ui-board/test-support"]
    );
}
