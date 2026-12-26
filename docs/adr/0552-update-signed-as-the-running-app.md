# 0552. An update must be signed as the running app is: same signer, same app, through Apple's chain on macOS

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Checksums only show that a package arrived as the release published it. An update must also come
from the developer who made the running app, so it never swaps in a build someone else made.
The team and identifier that `codesign --display --verbose=2` prints (on stderr, as its
`TeamIdentifier=` and `Identifier=` lines) are the bundle's own claims: a self-signed certificate
can make them. An ad hoc signature has no team (`not set`). On Windows, PowerShell's
`Get-AuthenticodeSignature` reports a status and the signer certificate's subject; a path written
into a PowerShell script's text could be read as code. A console program started from the app on
Windows flashes a console window unless asked not to. Linux packages, and builds made without
signing credentials, are unsigned.

## Decision
- `signed_alike` refuses an update whose signature is not valid when the running app's is, whose
  signer differs from a running app that has one, or whose app identifier differs. An unsigned
  running app (a Linux package, or a build without credentials) relies on the checksum alone.
- `signer` reads a Mac bundle with `codesign --verify --deep --strict` and `codesign --display`
  (`codesign_details`: a missing or `not set` field is none), and a Windows installer with
  `authenticode_command` (`authenticode`: a signer only when the status is `Valid`). AppImage and
  .deb packages have none.
- `running_signer` reads the running program itself on Windows (`current_exe`; unsigned when not
  known) and the installation elsewhere.
- For a Developer ID Mac app, `signed_as_running` also requires the update to pass
  `codesign --verify` against `developer_requirement`: Apple's own certificate chain
  (`anchor apple generic`), the running app's identifier and its team as the leaf certificate's
  OU. `codesign_verify` puts the path after every option, because `codesign` takes anything after
  the first path as another bundle.
- `authenticode_command` passes the path in the `KCHESS_SIGNED` environment variable, never in the
  script's text, and on Windows starts PowerShell with `CREATE_NO_WINDOW`.

## Consequences
A new package kind must say how its signer is read, or it falls back to the checksum alone.
Comparing only what `codesign --display` prints would accept a self-signed impostor; the
requirement check must stay. Changing how a release is signed (team, identifier or certificate)
makes every installed app refuse the update.

## Where
- `crates/kchess-updater/src/signing.rs`: `Signer`, `signed_alike`, `signer`, `codesign_verify`,
  `codesign_details`, `authenticode_command`, `authenticode`, `running_signer`,
  `signed_as_running`, `developer_requirement`, `meets_requirement`
- `crates/kchess-updater/src/tests.rs`: `an_update_is_signed_as_the_app_it_replaces`
- `crates/kchess-updater/src/tests/tools.rs`: `codesign_names_the_team_and_the_app`,
  `authenticode_is_valid_only_when_powershell_says_so`, `a_bundle_is_signed_as_codesign_says`
