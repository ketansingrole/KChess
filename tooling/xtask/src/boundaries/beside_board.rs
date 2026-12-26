const BESIDE_THE_BOARD: [(&str, &str); 3] = [
    (
        "kchess-ui-nav",
        "the shell and the board pages' layout; a page's board is the page's",
    ),
    ("kchess-ui-audio", "sounds and voice; the board plays them"),
    (
        "kchess-ui-data",
        "the lists and databases; the board links to their players and its tests start them",
    ),
];

fn naming_the_board(metadata: &serde_json::Value) -> Vec<String> {
    let mut found = Vec::new();
    for package in metadata["packages"].as_array().into_iter().flatten() {
        let Some(name) = package["name"].as_str() else {
            continue;
        };
        if !BESIDE_THE_BOARD.iter().any(|(beside, _)| *beside == name) {
            continue;
        }
        for dependency in package["dependencies"].as_array().into_iter().flatten() {
            if dependency["kind"].is_null() && dependency["name"] == "kchess-ui-board" {
                found.push(format!("{name} → kchess-ui-board"));
            }
        }
    }
    found
}

#[test]
fn the_shell_and_the_sounds_build_beside_the_board() {
    let metadata = crate::util::cargo_metadata(true).unwrap();
    let found = naming_the_board(&metadata);
    assert!(
        found.is_empty(),
        "a crate every page waits for names the board; move what it uses below the board: {found:?}"
    );
}
