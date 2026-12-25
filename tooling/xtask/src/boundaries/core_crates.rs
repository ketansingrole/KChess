use super::{built_from, path_to};

const CORE_CRATES: [&str; 9] = [
    "kchess-core-base",
    "kchess-core-store",
    "kchess-core-lichess",
    "kchess-core-chesscom",
    "kchess-core-voice",
    "kchess-core-gamedb",
    "kchess-core-engine",
    "kchess-core",
    "kchess-service",
];

fn ui_crates_building_the_core(metadata: &serde_json::Value) -> Vec<String> {
    let built = built_from(metadata);
    let mut ui: Vec<&str> = built
        .keys()
        .copied()
        .filter(|name| {
            matches!(
                crate::members::role(name),
                crate::members::Role::Ui | crate::members::Role::Page | crate::members::Role::App
            )
        })
        .collect();
    ui.sort_unstable();
    ui.into_iter()
        .filter_map(|start| path_to(&built, start, |name| CORE_CRATES.contains(&name)))
        .collect()
}

#[test]
fn the_crates_the_app_is_built_from_never_build_the_core() {
    let text = crate::util::output(
        "cargo",
        &["metadata", "--no-deps", "--format-version", "1", "--locked"],
    )
    .expect("cargo metadata");
    let metadata = serde_json::from_str(&text).expect("its JSON");
    let found = ui_crates_building_the_core(&metadata);
    assert!(
        found.is_empty(),
        "a UI crate or the app builds the core; name `kchess-client` instead (the app's tests \
         embed one through a dev-dependency, its benchmark through `embedded-core`): {found:?}"
    );
}
