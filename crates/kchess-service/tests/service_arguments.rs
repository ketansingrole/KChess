use kchess_service::protocol::StartReport;

#[tokio::test]
async fn a_service_started_with_wrong_arguments_says_why_as_it_stops() {
    let profile = tempfile::tempdir().expect("profile");
    let programs = tempfile::tempdir().expect("programs");
    let service =
        kchess_testkit::build::own_copy("kchess-service", "kchess-service", programs.path())
            .expect("the service builds");
    for (wrong, said) in [
        (["--config", "{"], "invalid --config"),
        (["--idle-ms", "soon"], "invalid --idle-ms"),
        (
            ["--colour", "blue"],
            "unknown or incomplete option --colour",
        ),
    ] {
        let ran = tokio::process::Command::new(&service)
            .arg("serve")
            .arg("--profile")
            .arg(profile.path())
            .args(wrong)
            .output()
            .await
            .expect("ran");
        assert_eq!(ran.status.code(), Some(2), "{wrong:?}");
        let line = String::from_utf8(ran.stdout).expect("text");
        match StartReport::read(&line) {
            Some(StartReport::Failed { message, .. }) => assert!(
                message.starts_with("The KChess core could not start: ") && message.contains(said),
                "{message}"
            ),
            other => panic!("{wrong:?} reported {other:?} in {line:?}"),
        }
    }
    let ran = tokio::process::Command::new(&service)
        .arg("serve")
        .output()
        .await
        .expect("ran");
    assert_eq!(
        StartReport::read(&String::from_utf8(ran.stdout).expect("text")),
        Some(StartReport::failed(
            kchess_contracts::said::the_kchess_core_could_not_start("--profile is required")
        ))
    );
}
