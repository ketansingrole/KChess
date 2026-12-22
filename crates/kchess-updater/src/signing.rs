use super::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Signer {
    pub(crate) valid: bool,
    pub(crate) identity: Option<String>,
    pub(crate) app: Option<String>,
}

pub(crate) fn signed_alike(running: &Signer, update: &Signer) -> Result<(), CoreError> {
    if running.valid && !update.valid {
        return Err(CoreError::new(said::UPDATE_NOT_SIGNED_BY_KCHESS)
            .with_detail("the signature is not valid"));
    }
    if running.identity.is_some() && update.identity != running.identity {
        return Err(CoreError::new(said::UPDATE_NOT_SIGNED_BY_KCHESS)
            .with_detail("another developer signed it"));
    }
    if running.app.is_some() && update.app != running.app {
        return Err(
            CoreError::new(said::UPDATE_NOT_SIGNED_BY_KCHESS).with_detail("it is another app")
        );
    }
    Ok(())
}

pub(crate) fn signer(tools: &Tools, package: Package, path: &Path) -> Signer {
    match package {
        Package::MacZip => Signer {
            valid: succeeds(codesign_verify(tools, path, None)),
            ..codesign_details(&stderr_of(codesign_display(tools, path)))
        },
        Package::WindowsInstaller => authenticode(&stdout_of(authenticode_command(tools, path))),
        Package::AppImage | Package::Deb => Signer::default(),
    }
}

pub(crate) fn codesign_verify(tools: &Tools, path: &Path, requirement: Option<&str>) -> Command {
    let mut codesign = Command::new(&tools.codesign);
    codesign.args(["--verify", "--deep", "--strict"]);
    if let Some(requirement) = requirement {
        codesign.args(["-R", requirement]);
    }
    codesign.arg(path);
    codesign
}

fn codesign_display(tools: &Tools, path: &Path) -> Command {
    let mut codesign = Command::new(&tools.codesign);
    codesign.args(["--display", "--verbose=2"]).arg(path);
    codesign
}

pub(crate) fn codesign_details(details: &str) -> Signer {
    let field = |key: &str| {
        details
            .lines()
            .find_map(|line| line.strip_prefix(key))
            .map(str::trim)
            .filter(|value| !value.is_empty() && *value != "not set")
            .map(str::to_string)
    };
    Signer {
        valid: false,
        identity: field("TeamIdentifier="),
        app: field("Identifier="),
    }
}

fn authenticode_command(tools: &Tools, path: &Path) -> Command {
    let mut powershell = Command::new(&tools.powershell);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        powershell.creation_flags(CREATE_NO_WINDOW);
    }
    powershell
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "$s = Get-AuthenticodeSignature -LiteralPath $env:KCHESS_SIGNED; \
             \"$($s.Status)`n$($s.SignerCertificate.Subject)\"",
        ])
        .env("KCHESS_SIGNED", path);
    powershell
}

pub(crate) fn authenticode(output: &str) -> Signer {
    let mut lines = output.lines().map(str::trim);
    let valid = lines.next() == Some("Valid");
    Signer {
        valid,
        identity: lines
            .next()
            .filter(|subject| valid && !subject.is_empty())
            .map(str::to_string),
        app: None,
    }
}

#[allow(
    clippy::disallowed_methods,
    reason = "the updater's own thread runs it (`on_runtime`); allowed, not expected, since some platforms' builds have no such call"
)]
fn succeeds(mut command: Command) -> bool {
    command
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[allow(
    clippy::disallowed_methods,
    reason = "the updater's own thread runs it (`on_runtime`); allowed, not expected, since some platforms' builds have no such call"
)]
fn stderr_of(mut command: Command) -> String {
    command
        .output()
        .map(|output| String::from_utf8_lossy(&output.stderr).to_string())
        .unwrap_or_default()
}

#[allow(
    clippy::disallowed_methods,
    reason = "the updater's own thread runs it (`on_runtime`); allowed, not expected, since some platforms' builds have no such call"
)]
fn stdout_of(mut command: Command) -> String {
    command
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).to_string())
        .unwrap_or_default()
}

pub(crate) fn running_signer(tools: &Tools, install: &Install, exe: Option<&Path>) -> Signer {
    match install.package {
        Package::WindowsInstaller => exe
            .map(|exe| signer(tools, install.package, exe))
            .unwrap_or_default(),
        package => signer(tools, package, &install.path),
    }
}

pub(crate) fn signed_as_running(
    tools: &Tools,
    package: Package,
    install: &Install,
    staged: &Path,
) -> Result<(), CoreError> {
    let exe = std::env::current_exe().ok();
    let running = running_signer(tools, install, exe.as_deref());
    signed_alike(&running, &signer(tools, package, staged))?;
    if package == Package::MacZip
        && let (Some(team), Some(app)) = (&running.identity, &running.app)
        && !meets_requirement(tools, staged, &developer_requirement(app, team))
    {
        return Err(CoreError::new(said::UPDATE_NOT_SIGNED_BY_KCHESS)
            .with_detail("another developer signed it"));
    }
    Ok(())
}

pub(crate) fn developer_requirement(app: &str, team: &str) -> String {
    format!(
        "=anchor apple generic and identifier \"{app}\" and certificate leaf[subject.OU] = \"{team}\""
    )
}

pub(crate) fn meets_requirement(tools: &Tools, path: &Path, requirement: &str) -> bool {
    succeeds(codesign_verify(tools, path, Some(requirement)))
}
