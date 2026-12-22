use super::*;

use kchess_contracts::said;
use kchess_service::protocol::{self, Frame, RefuseReason, read_frame, write_frame};
use kchess_service::{discovery, transport};
use serde_json::json;

const IDLE: Duration = Duration::from_millis(300);

async fn raw_hello(profile: &Path, token: String, protocol: String) -> Frame {
    let info = discovery::read_info(profile).expect("core.json");
    let stream = transport::connect(Path::new(&info.socket))
        .await
        .expect("socket");
    let (mut reader, mut writer) = tokio::io::split(stream);
    write_frame(
        &mut writer,
        &Frame::Hello {
            token,
            kind: "test".into(),
            release: "1999.1.0".into(),
            protocol,
            capabilities: Vec::new(),
        },
    )
    .await
    .expect("hello");
    read_frame(&mut reader)
        .await
        .expect("answer")
        .expect("a frame")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_with_a_wrong_token_is_refused() {
    let profile = tempfile::tempdir().expect("profile");
    let service = spawn_service(profile.path(), Duration::from_secs(30)).await;
    let (_gpui, _events) = connect(profile.path(), "gpui").await;

    let wrong = raw_hello(profile.path(), "0".repeat(64), protocol::protocol()).await;
    assert!(matches!(
        wrong,
        Frame::Refuse {
            reason: RefuseReason::Unauthorized,
            ..
        }
    ));

    service.abort();
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_closing_core_lets_nobody_in() {
    let profile = tempfile::tempdir().expect("profile");
    let service = spawn_service(profile.path(), Duration::from_secs(30)).await;
    let (gpui, _events) = connect(profile.path(), "gpui").await;
    let socket =
        std::path::PathBuf::from(discovery::read_info(profile.path()).expect("info").socket);
    drop(gpui);
    let token = discovery::read_token(profile.path()).expect("token");
    let info = discovery::read_info(profile.path()).expect("core.json");
    let say_hello = |stream: transport::Stream, release: &str| {
        let release = release.to_string();
        let token = token.clone();
        async move {
            let (mut reader, mut writer) = tokio::io::split(stream);
            let hello = Frame::Hello {
                token,
                kind: "test".into(),
                release,
                protocol: protocol::protocol(),
                capabilities: Vec::new(),
            };
            write_frame(&mut writer, &hello).await.expect("hello");
            read_frame(&mut reader).await.ok().flatten()
        }
    };

    let second = tokio::time::timeout(WAIT, async {
        loop {
            let first = transport::connect(Path::new(&info.socket))
                .await
                .expect("socket");
            let second = transport::connect(Path::new(&info.socket))
                .await
                .expect("socket");
            match say_hello(first, "1999.1.0").await {
                Some(Frame::Refuse { sole: true, .. }) => return second,
                Some(Frame::Refuse { sole: false, .. }) => {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                answer => panic!("not refused for its release: {answer:?}"),
            }
        }
    })
    .await
    .expect("the core lets go of the window that left");
    let late = say_hello(second, &protocol::release()).await;
    assert!(
        !matches!(late, Some(Frame::Welcome { .. })),
        "welcomed into a closing core: {late:?}"
    );
    tokio::time::timeout(WAIT, service)
        .await
        .expect("the service closes")
        .expect("closed cleanly");
    assert!(!socket.exists(), "the socket goes with it");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_call_is_answered_as_cancelled() {
    let profile = tempfile::tempdir().expect("profile");
    let service = spawn_service(profile.path(), Duration::from_secs(30)).await;
    let (_gpui, _events) = connect(profile.path(), "gpui").await;
    let info = discovery::read_info(profile.path()).expect("core.json");
    let stream = transport::connect(Path::new(&info.socket))
        .await
        .expect("socket");
    let (mut reader, mut writer) = tokio::io::split(stream);
    let hello = Frame::Hello {
        token: discovery::read_token(profile.path()).expect("token"),
        kind: "raw".into(),
        release: protocol::release(),
        protocol: protocol::protocol(),
        capabilities: vec![Capability::Browser],
    };
    write_frame(&mut writer, &hello).await.expect("hello");
    let next = async |reader: &mut tokio::io::ReadHalf<transport::Stream>| {
        tokio::time::timeout(WAIT, read_frame(reader))
            .await
            .expect("a frame in time")
            .expect("read")
            .expect("a frame")
    };
    assert!(matches!(next(&mut reader).await, Frame::Welcome { .. }));

    let call = Frame::Call {
        id: 1,
        method: "connectLichess".into(),
        args: Vec::new(),
    };
    write_frame(&mut writer, &call).await.expect("call");
    loop {
        if let Frame::Event { name, payload } = next(&mut reader).await
            && name == "host:request"
            && payload["kind"] == "openExternal"
        {
            break;
        }
    }
    write_frame(&mut writer, &Frame::Cancel { id: 1 })
        .await
        .expect("cancel");
    let answer = loop {
        if let Frame::Result { id: 1, answer } = next(&mut reader).await {
            break answer.into_result();
        }
    };
    let refused = answer.expect_err("cancelled");
    assert!(refused.aborted);
    assert_eq!(refused.said, said::THE_CALL_WAS_CANCELLED);
    service.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn hello_is_read_up_to_its_limit() {
    let profile = tempfile::tempdir().expect("profile");
    let service = spawn_service(profile.path(), Duration::from_secs(30)).await;
    let (_gpui, _events) = connect(profile.path(), "gpui").await;
    let near = "w".repeat(60_000);
    let (near, _) = Client::connect(profile.path(), &window(&near))
        .await
        .expect("welcomed");
    drop(near);
    let over = "w".repeat(70_000);
    assert!(
        Client::connect(profile.path(), &window(&over))
            .await
            .is_err()
    );
    service.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_suspended_window_stops_watching() {
    let (ended, mut feeds_ended) = tokio::sync::mpsc::unbounded_channel();
    let (opened, mut feeds_opened) = tokio::sync::mpsc::unbounded_channel();
    let ended = std::sync::Mutex::new(ended);
    let opened = std::sync::Mutex::new(opened);

    let lichess = kchess_testkit::Server::start(move |request, out| {
        let _ = opened
            .lock()
            .expect("opened")
            .send(request.path().to_owned());
        let streamed = kchess_testkit::ndjson_stream(
            out,
            Vec::new(),
            Duration::from_secs(1),
            || true,
            |_| None,
        );
        let _ = ended.lock().expect("ended").send(());
        streamed
    })
    .expect("a stand-in Lichess");
    let profile = tempfile::tempdir().expect("profile");
    let mut config = Config::new(profile.path().to_path_buf());
    config.test = Some(kchess_core::TestSwitches {
        lichess_origin: Some(lichess.base().to_owned()),
        ..Default::default()
    });
    let service = serving(config, Duration::from_secs(30)).await;
    let (gpui, _events) = connect(profile.path(), "gpui").await;
    gpui.call("watch", vec![json!({ "gameId": "Game0001" })])
        .await
        .expect("watching");
    tokio::time::timeout(WAIT, feeds_opened.recv())
        .await
        .expect("the game is streamed")
        .expect("a feed");
    assert!(feeds_ended.try_recv().is_err(), "the feed is open");
    gpui.suspend();
    tokio::time::timeout(WAIT, feeds_ended.recv())
        .await
        .expect("the feed ends once the window is suspended")
        .expect("ended");
    service.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn two_windows_share_one_core_and_see_each_others_writes() {
    let profile = tempfile::tempdir().expect("profile");
    let service = spawn_service(profile.path(), Duration::from_secs(30)).await;
    let (gpui, _gpui_events) = connect(profile.path(), "gpui").await;
    let (second, mut second_events) = connect(profile.path(), "second").await;
    assert_ne!(gpui.connection(), second.connection());
    assert_eq!(second.release(), protocol::release());

    gpui.call(
        "studyCommand",
        vec![json!({ "op": "save", "name": "Shared", "pgn": "1. e4 *" })],
    )
    .await
    .expect("saved");
    let change = event(&mut second_events, "profile:changed").await;
    assert_eq!(change["areas"], json!(["studies"]));
    assert_eq!(change["origin"], json!(gpui.connection()));

    let library = second.call("library", vec![]).await.expect("library");
    let names: Vec<&str> = library["studies"]
        .as_array()
        .expect("studies")
        .iter()
        .filter_map(|study| study["name"].as_str())
        .collect();
    assert!(
        names.contains(&"Shared"),
        "the other window reads it: {names:?}"
    );

    drop((gpui, second));
    service.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_window_that_stops_reading_is_cut_off_and_cleaned_up() {
    let profile = tempfile::tempdir().expect("profile");
    let service = spawn_service(profile.path(), IDLE).await;
    let (gpui, _gpui_events) = connect(profile.path(), "gpui").await;

    let info = discovery::read_info(profile.path()).expect("core.json");
    let stream = transport::connect(Path::new(&info.socket))
        .await
        .expect("socket");
    let (_reader, mut writer) = tokio::io::split(stream);
    write_frame(
        &mut writer,
        &Frame::Hello {
            token: discovery::read_token(profile.path()).expect("token"),
            kind: "stalled".into(),
            release: protocol::release(),
            protocol: protocol::protocol(),
            capabilities: vec![Capability::Focus],
        },
    )
    .await
    .expect("hello");
    gpui.call("library", vec![]).await.expect("joined");

    for round in 0..40_000 {
        gpui.focus(round % 2 == 0);
        if round % 512 == 511 {
            gpui.call("library", vec![]).await.expect("kept up");
        }
    }
    gpui.call("library", vec![]).await.expect("still served");
    drop(gpui);

    tokio::time::timeout(WAIT, service)
        .await
        .expect("the stalled window was disconnected")
        .expect("closed cleanly");
    drop(writer);
}

#[tokio::test(flavor = "multi_thread")]
async fn another_release_with_the_same_protocol_gets_a_core_of_its_own() {
    let profile = tempfile::tempdir().expect("profile");
    let service = spawn_service(profile.path(), Duration::from_secs(30)).await;
    let token = discovery::read_token(profile.path()).expect("token");
    let answer = raw_hello(profile.path(), token, protocol::protocol()).await;
    assert!(
        matches!(
            answer,
            Frame::Refuse {
                reason: RefuseReason::Version,
                sole: true,
                ..
            }
        ),
        "{answer:?}"
    );
    tokio::time::timeout(WAIT, service)
        .await
        .expect("the core makes way for the other release")
        .expect("closed cleanly");
}
