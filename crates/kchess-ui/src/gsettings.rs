#[expect(
    clippy::disallowed_methods,
    reason = "each setting's `refresh` runs it on the background executor"
)]
pub(crate) fn get(schema: &str, key: &str) -> Option<String> {
    std::process::Command::new("gsettings")
        .args(["get", schema, key])
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
}
