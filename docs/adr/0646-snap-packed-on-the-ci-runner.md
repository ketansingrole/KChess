# 0646. CI packs the Snap on its own Ubuntu 24.04 runner, as root, in snapcraft's destructive mode

Status: Accepted. Recorded from code comments, 2026-12-12. Its executables come from the 22.04
package job since [0944](0944-linux-packages-build-on-ubuntu-22-04.md).

## Context
The Snap's base is `core24`, Ubuntu 24.04, which the Snap job's runner runs. snapcraft installs
the Snap's stage packages with apt, so it needs root. Packed in LXD, each run also downloaded
Ubuntu's image to create the build instance (196 builds to 2026-11-10: 1.5 minutes as a rule, 21
minutes once) and fetched the packages from Ubuntu's archive rather than the runner's mirror.
snapcraft writes only inside its project folder.

## Decision
With `KCHESS_SNAP_DESTRUCTIVE=1`, which the Snap action sets, `snapcraft_pack` runs
`sudo snapcraft pack --destructive-mode` on the runner itself; without it, plain
`snapcraft pack`, and snapcraft chooses its build environment. `snap` packs `kchess.snap` inside
the staged project and then moves it to the output folder, copying when a rename across
filesystems fails.

## Consequences
The runner's own system takes the stage packages, so destructive mode belongs only on a
throwaway runner whose release matches the Snap's base; moving the base to a new Ubuntu release
moves the runner with it. A local run without the switch keeps snapcraft's isolated build.

## Where
- `tooling/xtask/src/package/linux.rs`: `snapcraft_pack`, `snap`, `snapcraft_yaml`
- `.github/actions/snap/action.yml`
