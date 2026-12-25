use super::{built_from, path_to};

const APART: [(&str, &str, &str); 1] = [(
    "kchess-core-engine",
    "kchess-core-lichess",
    "the engines reach Lichess's engine host through `kchess_core_base::external_engine` and \
     its reviews through `engine::bridge::FetchLichess` (2026-12-04: the engines named Lichess, \
     so they waited for it to build and rebuilt after every edit to it)",
)];

fn apart_crates_building_each_other(metadata: &serde_json::Value) -> Vec<String> {
    let built = built_from(metadata);
    APART
        .iter()
        .filter_map(|(from, to, _)| path_to(&built, from, |name| name == *to))
        .collect()
}

#[test]
fn the_engines_never_build_the_lichess_client() {
    let text = crate::util::output(
        "cargo",
        &["metadata", "--no-deps", "--format-version", "1", "--locked"],
    )
    .expect("cargo metadata");
    let metadata = serde_json::from_str(&text).expect("its JSON");
    let found = apart_crates_building_each_other(&metadata);
    assert!(
        found.is_empty(),
        "a core crate builds one it is kept apart from ({APART:?}); hand it what it needs \
         through `kchess-core` instead: {found:?}"
    );
}
