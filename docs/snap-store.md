# Snap Store

The existing `kchess` Snap Store identity belongs to Ketan Singrole. Its new source is
[ketansingrole/KChess](https://github.com/ketansingrole/KChess) (named `KChess-V2` until
December 2026), which replaced the original `ketansingrole/KChess` project. Keep the registered snap name so installed users receive updates.

## Release flow

The Release workflow builds an amd64, strict-confinement core24 Snap using the same desktop
payload as the AppImage and Debian packages: their executables, linked on Ubuntu 22.04, packed on
an Ubuntu 24.04 runner, the Snap's base ([ADR 0944](adr/0944-linux-packages-build-on-ubuntu-22-04.md)). The Snap is attached to the draft with
`SHA256SUMS.txt`. Manual Release runs only produce artifacts.

After reviewing and publishing a stable GitHub release, Publish Snap downloads that release's
versioned `.snap`, verifies its SHA-256 against the published checksums, and uploads it to
`latest/stable`. Drafts and prereleases do not publish to the store. For upload failures,
rerun the failed Publish Snap job; do not move the tag or replace published assets.

Snap Store manages installed Snap updates. KChess disables its GitHub updater inside a Snap.
The sandbox needs network access, a localhost listener for Lichess OAuth, desktop/GPU/audio
interfaces, and home access for PGNs. Microphone and password-manager interfaces may need
manual connection or Store approval.

From 2026.10.16 the Snap is the Rust app, built by `cargo xtask package --snap` with the
GNOME extension and Mesa's Vulkan drivers. It keeps the store name, strict confinement and the
Electron Snap's plugs (it no longer needs `browser-support`), and its profile is the same folder
(`$SNAP_USER_DATA/.config/KChess`), so the store's update replaces the Electron Snap in place.

```sh
sudo snap connect kchess:audio-record
sudo snap connect kchess:password-manager-service
```

Test on a Linux desktop before the first stable migration: launch the installed Snap, play
Stockfish, log in to Lichess, restart with saved credentials, import/export a PGN, and test
voice input. Existing users should back up important PGNs before the first V2 update; this
project does not promise migration of the legacy 2020 application's data format.

## One-time publishing credential

On a trusted Linux machine with Snapcraft, export a credential scoped to this package and
stable channel, then store it directly as a GitHub Actions secret (never commit it or paste it
into chat):

```sh
snapcraft export-login --snaps=kchess --channels=latest/stable \
  --acls=package_access,package_push,package_release snap-store.credentials
gh secret set SNAPCRAFT_STORE_CREDENTIALS --repo ketansingrole/KChess < snap-store.credentials
rm snap-store.credentials
```

Set an expiry suitable for your maintenance policy using `--expires` and renew before expiry.
See [Snapcraft authentication](https://snapcraft.io/docs/snapcraft-authentication/).
Do not connect Snapcraft's automatic source builds to the old repository; GitHub release
publication is the only intended stable publishing trigger.

## Credential setup from macOS with Colima

The existing Colima VM can run Snapcraft; a separate Linux machine is unnecessary.
Install it once inside the VM:

```sh
colima ssh -- sudo sh -c 'apt-get update && apt-get install -y snapd && systemctl enable --now snapd.socket && snap wait system seed.loaded && snap install snapcraft --classic'
```

Run the export interactively in your Mac Terminal, complete Ubuntu One authentication,
and send the file directly to GitHub without printing its contents:

```sh
colima ssh -- sh -c 'umask 077; snapcraft export-login --snaps=kchess --channels=latest/stable --acls=package_access,package_push,package_release /tmp/kchess-store.credentials'
colima ssh -- cat /tmp/kchess-store.credentials | gh secret set SNAPCRAFT_STORE_CREDENTIALS --repo ketansingrole/KChess
# Remove only after gh confirms the secret was stored successfully.
colima ssh -- rm /tmp/kchess-store.credentials
```

## Listing

Maintain the title, summary, description, icon, current screenshots, GPL-3.0-or-later license,
source URL and issue URL at [the listing dashboard](https://snapcraft.io/kchess/listing).
Store metadata is managed separately from package uploads; do not overwrite curated store
copy automatically on each release.
