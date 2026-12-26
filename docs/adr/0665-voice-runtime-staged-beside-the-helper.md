# 0665. The voice runtime is staged as one folder beside the helper, thinned and completed for each platform, and restaged only when the helper is newer

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The `kchess-voice` helper loads libvosk from beside its executable (ADR 0072). The official
prebuilt libvosk for Windows is built with MinGW and does not run without MinGW's C++ runtime
(`libstdc++-6.dll`, `libgcc_s_seh-1.dll`, `libwinpthread-1.dll`) beside it. The macOS library is
universal (Apple Silicon and Intel), and KChess ships only Apple Silicon. A build of this
repository finds the helper in `target/voice-runtime` (`installed::BUILT_VOICE`) when nothing is
beside the app. Staging removes and remakes that folder, which disturbs a helper the core service
is running from it.

## Decision
- `stage` copies the built helper, the pinned archive's members `pin` lists for this
  platform (on Windows libvosk and the three MinGW runtime libraries) and the notices in
  `crates/kchess-voice/licenses` into one folder, `target/voice-runtime`, which the packagers and
  a development run both use.
- On macOS each staged library is thinned to `arm64` with `lipo`.
- `stage_if_outdated`, which `cargo xtask app` calls, restages only when nothing is staged or the
  built helper is newer than the staged one (`outdated`), so a running helper is left alone when
  nothing changed.

## Consequences
A new libvosk pin for Windows must keep the MinGW runtime it was built with in `pin`'s files.
Shipping Intel Macs means dropping the `lipo` step. A development run that always restaged would
pull the folder from under a running helper; restaging after a rebuild is what
`stop_outdated_service` (ADR 0363) answers by restarting the core service.

## Where
- `tooling/xtask/src/voice.rs`: `pin`, `stage_if_outdated`, `outdated`, `stage`
- `crates/kchess-delta/src/installed.rs`: `BUILT_VOICE`
- `crates/kchess-client/src/layout.rs`
