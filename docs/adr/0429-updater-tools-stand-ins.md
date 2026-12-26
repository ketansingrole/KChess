# 0429. An update runs each platform's programs through `Tools`, which tests replace

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Checking and installing an update runs programs that only one platform has: `codesign` checks and
describes a macOS bundle's signature, PowerShell reads a Windows program's Authenticode signature,
`ditto` unpacks a macOS update's zip, and `pkexec` asks for an administrator's permission to run
the package manager for a .deb. A reopened app, and the .deb helper, wait for this process to exit.
Called by name inside the code that runs them, each platform's path could only be tested on that
platform. A macOS bundle's signature covers its symbolic links and extended attributes, which a
plain unzip does not keep.

## Decision
The programs, and the process a reopened app waits for (`after`), are fields of `Tools`, apart from
the code that runs them. `Tools::system` names the platform's own programs and this process; the
tests give stand-ins for the ones the platform lacks. The macOS signature checks run on any Unix
through a scripted `codesign`; no test runs `ditto`, `pkexec` or PowerShell through one yet. The
macOS zip is unpacked with `ditto -x -k` (`unpack`), which keeps the bundle's links and attributes.

## Consequences
A new program an update runs becomes a field of `Tools`, with a stand-in in the tests. Replacing
`ditto` with an unzip that drops links or attributes breaks the bundle's signature.

## Where
- `crates/kchess-updater/src/lib.rs`: `Tools`, `Tools::system`
- `crates/kchess-updater/src/download.rs`: `unpack`
- `crates/kchess-updater/src/tests/tools.rs`
