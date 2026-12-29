use kchess_core::{Config, Core};
use serde_json::json;

use crate::support;

#[tokio::test]
async fn a_piece_drawn_by_the_player_outlives_the_file_it_came_from() {
    let (profile, files) = (
        tempfile::tempdir().expect("profile"),
        tempfile::tempdir().expect("files"),
    );
    let open =
        || Core::open(Config::new(profile.path().to_path_buf()), support::host()).expect("opens");
    let drawing = files.path().join("rocket.svg");
    std::fs::write(
        &drawing,
        "<svg xmlns='http://www.w3.org/2000/svg' width='8' height='8'>\
         <circle cx='4' cy='4' r='3' fill='red'/></svg>",
    )
    .expect("writes");
    let core = open();
    let added = core
        .call(
            "addOwnPicture",
            vec![json!(drawing.to_string_lossy()), json!("piece")],
        )
        .await
        .expect("adds");
    let id = added["id"].as_str().expect("an id");
    let mut settings = core.call("desktopSettings", vec![]).await.expect("reads");
    settings["ownPieces"] = json!(format!("yB={id}"));
    core.call("saveDesktopSettings", vec![settings])
        .await
        .expect("saves");
    core.close().await;
    std::fs::remove_file(&drawing).expect("removes");

    let core = open();
    let kept = core.call("ownPictures", vec![]).await.expect("reads");
    assert_eq!(kept, json!([added]));
    core.close().await;
}
