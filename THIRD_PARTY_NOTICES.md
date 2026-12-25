# Third-party notices

KChess is licensed under the GPL-3.0-or-later (see [`LICENSE`](LICENSE)). It is built
on the following projects, each under its own license. Every package carries the license text
of every crate compiled into it, including indirect dependencies, as `THIRD_PARTY_LICENSES.txt`
beside the app (written by `cargo xtask licenses` when it is packaged).

## Code that ships in the app

The app (`apps/gpui`), its core service (`kchess-service`), the command line (`kchess-cli`) and
the speech recognition helper (`kchess-voice`) are Rust. `cargo xtask notices` checks that every
crate they depend on directly is named here.

| Project | License | Used for |
| ------- | ------- | -------- |
| [`shakmaty`](https://github.com/niklasf/shakmaty)                                                                                                 | GPL-3.0-or-later                                                       | Chess and variant rules in the core's native rules (`crates/kchess-domain`)            |
| [`serde`](https://serde.rs), `serde_json`                                                                                                         | MIT OR Apache-2.0                                                      | Documents passed between the core and its native rules                                 |
| [`thiserror`](https://github.com/dtolnay/thiserror)                                                                                               | MIT OR Apache-2.0                                                      | Error types in the app's UI toolkit (`gpui`)                                           |
| [`memchr`](https://github.com/BurntSushi/memchr)                                                                                                  | MIT OR Unlicense                                                       | Scanning the puzzle database CSV in the native rules                                   |
| [`schemars`](https://github.com/GREsau/schemars) | MIT | The schema of what crosses between the core service and the app, which two builds compare before sharing a core |
| [`rusqlite`](https://github.com/rusqlite/rusqlite) (bundled SQLite)                                                                               | MIT (SQLite: public domain)                                            | The core's game library, studies, settings and puzzle database                         |
| [`tokio`](https://tokio.rs), `tokio-util`                                                                                                         | MIT                                                                    | The core's async runtime, engine processes and cancellation                            |
| [`reqwest`](https://github.com/seanmonstar/reqwest)                                                                                               | MIT OR Apache-2.0                                                      | HTTPS requests and streams to Lichess and engine downloads                             |
| [`http`](https://github.com/hyperium/http)                                                                                                        | MIT OR Apache-2.0                                                      | Answers a test transport gives in place of the network                                 |
| [`hyper`](https://github.com/hyperium/hyper)                                                                                                      | MIT                                                                    | Telling an HTTP/2 connection found dead by its ping from a slow answer                 |
| [`rustls`](https://github.com/rustls/rustls) | Apache-2.0 OR ISC OR MIT | TLS for those requests, checking certificates against the system's store, with `ring` for its cryptography |
| [`futures-util`](https://github.com/rust-lang/futures-rs)                                                                                         | MIT OR Apache-2.0                                                      | Reading streamed responses in the core                                                 |
| [`bytes`](https://github.com/tokio-rs/bytes)                                                                                                      | MIT                                                                    | Downloads resumed after a dropped connection                                           |
| [`ruzstd`](https://github.com/KillingSpark/zstd-rs)                                                                                               | MIT                                                                    | Decompressing the downloaded puzzle database                                           |
| [`getrandom`](https://github.com/rust-random/getrandom), [`uuid`](https://github.com/uuid-rs/uuid)                                                | MIT OR Apache-2.0                                                      | Random ids for studies and chapters                                                    |
| [`sha2`](https://github.com/RustCrypto/hashes), [`base64`](https://github.com/marshallpierce/rust-base64)                                         | MIT OR Apache-2.0                                                      | Engine download checks and the Lichess sign-in challenge                               |
| [`flate2`](https://github.com/rust-lang/flate2-rs), [`tar`](https://github.com/composefs/tar-rs) (crate), [`zip`](https://github.com/zip-rs/zip2) | MIT OR Apache-2.0 (`zip`: MIT)                                         | Unpacking a downloaded engine; importing a `.zip` of PGN files; gzip-compressed API answers (through `reqwest`) |
| [`sevenz-rust2`](https://github.com/hasenbanck/sevenz-rust2) (with `lzma-rust2`, `ppmd-rust` and `bzip2`)                                         | Apache-2.0 (`ppmd-rust`: CC0-1.0 OR MIT-0)                             | Importing a `.7z` of PGN files into a game database                                    |
| [`qbsdiff`](https://github.com/hucsmn/qbsdiff) (with `bzip2` and `libbz2-rs-sys`)                                                                 | MIT (`bzip2`: MIT OR Apache-2.0; `libbz2-rs-sys`: bzip2-1.0.6)         | Small app updates: patches from the installed files to the next release's              |
| [`bzip2`](https://github.com/trifectatechfoundation/bzip2-rs) (with `libbz2-rs-sys`)                                                              | MIT OR Apache-2.0 (`libbz2-rs-sys`: bzip2-1.0.6)                       | Importing a `.pgn.bz2` (FICS's games) into a game database                             |
| [`shakmaty-syzygy`](https://github.com/niklasf/shakmaty-syzygy) | GPL-3.0-or-later | Reading the downloaded endgame tablebases (`crates/kchess-core-store/src/tablebase`) |
| [`tempfile`](https://github.com/Stebalien/tempfile)                                                                                               | MIT OR Apache-2.0                                                      | A private staging directory for engine downloads                                       |
| [`rustix`](https://github.com/bytecodealliance/rustix), [`libc`](https://github.com/rust-lang/libc)                                               | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT; MIT OR Apache-2.0 | Engine process signals and file checks on macOS and Linux; swapping in an update on macOS |
| [`aes-gcm`](https://github.com/RustCrypto/AEADs), [`keyring`](https://github.com/open-source-cooperative/keyring-rs)                              | Apache-2.0 OR MIT; MIT OR Apache-2.0                                   | Sealing Lichess logins in the profile with a key kept in the system's credential store |
| [`ring`](https://github.com/briansmith/ring) | Apache-2.0 AND ISC | Checking the release key's signature on an update's checksums; the cryptography of HTTPS (through `rustls`) |
| [Stockfish](https://stockfishchess.org) (official native build)                                                                                                   | GPL-3.0                                | The bundled computer opponent, beside the app, run as a separate UCI process                                                  |
| [Fairy-Stockfish](https://github.com/fairy-stockfish/Fairy-Stockfish) (built from source)                                                                         | GPL-3.0                                | The variant engine, beside the app, run as a separate UCI process                                                             |
| [GPUI](https://github.com/zed-industries/zed) (`gpui`, `gpui_platform_*`, `gpui_renderer_*`), [GPUI Kit](https://github.com/longbridge/gpui-kit) (`gpui-kit`, `gpui-component`, `gpui-base`)        | Apache-2.0                             | The window, rendering and interface components; `gpui` ships with window zoom, view caching and icon-drawing patches (`vendor/gpui/KCHESS-PATCH.md`), `gpui_platform_apple` with whole large glyphs (`vendor/gpui_platform_apple/KCHESS-PATCH.md`), `gpui_platform_macos` and `gpui_platform_windows` with typed replies to notifications, `gpui_renderer_d3d11` with offscreen drawing for the screenshot tests, `gpui_platform_linux` with a smallest window size that follows the interface size (their `KCHESS-PATCH.md`), `gpui-component` with Shift+F10 on a sidebar row (`vendor/gpui-component/KCHESS-PATCH.md`) |
| [`rodio`](https://github.com/RustAudio/rodio), [`cpal`](https://github.com/RustAudio/cpal), [Symphonia](https://github.com/pdeljanov/Symphonia)                   | MIT OR Apache-2.0; Apache-2.0; MPL-2.0 | Playing sounds, and the microphone for voice input                                                                            |
| [`resvg`](https://github.com/linebender/resvg) (`usvg`), [`tiny-skia`](https://github.com/RazrFalcon/tiny-skia), [`fontdb`](https://github.com/RazrFalcon/fontdb) | Apache-2.0 OR MIT; BSD-3-Clause; MIT   | Drawing pieces, and the pictures a game exports                                                                               |
| [`hayro`](https://github.com/LaurenzV/hayro) (`hayro-interpret`, `hayro-syntax`, `hayro-jbig2`, `hayro-ccitt`, `vello_cpu`, `kurbo`)                                | Apache-2.0 OR MIT                      | Drawing the pages of a chess book's PDF on the Books page, scanned pages included                                           |
| [`image`](https://github.com/image-rs/image) (`png`, `gif`, `zune-jpeg`)                                                                                          | MIT OR Apache-2.0                      | Reading board images and the Linux tray icon, and encoding exported PNGs                                                                               |
| [`gif`](https://github.com/image-rs/image-gif) | MIT OR Apache-2.0 | Encoding exported GIFs |
| [`dirs`](https://github.com/soc/dirs-rs), [`futures`](https://github.com/rust-lang/futures-rs)                  | MIT OR Apache-2.0                      | The Downloads folder, channels from the core                                                                                  |
| [`jiff`](https://github.com/BurntSushi/jiff)                                                                                                                      | Unlicense OR MIT                       | Dates and times in local time                                                                                                 |
| [`icu_datetime`](https://github.com/unicode-org/icu4x), `icu_decimal`, `icu_plurals`, `icu_calendar`, `icu_time`, `icu_locale_core`, `fixed_decimal` (ICU4X, with CLDR's data) | Unicode-3.0 | Dates, times, numbers and plural forms in the system's region formats |
| [`fluent-bundle`](https://github.com/projectfluent/fluent-rs), `fluent-syntax`, `unic-langid` (Project Fluent) | Apache-2.0 OR MIT | The interface's words, from the Fluent message catalog, with their plural forms |
| [`rust-embed`](https://pyrossh.dev/repos/rust-embed)                                                                                                              | MIT                                    | The boards, pieces, sounds and icons inside the app                                                                           |
| [`notify-rust`](https://github.com/hoodie/notify-rust) (`mac-notification-sys`, `tauri-winrt-notification`)                                                       | MIT OR Apache-2.0                      | Desktop notifications while KChess is in the background                                                                       |
| [`objc2`](https://github.com/madsmtm/objc2) (`objc2-foundation`, `objc2-av-foundation`, `block2`)                                                                 | MIT                                    | Reading and asking for microphone access on macOS                                                                             |
| [Fluent UI System Icons](https://github.com/microsoft/fluentui-system-icons) (`@fluentui/svg-icons` 1.1.345), Copyright (c) 2020 Microsoft Corporation | MIT | Interface icons (SVG files in `apps/gpui/assets/icons`, written by `cargo xtask icons`) |
| [`regex`](https://github.com/rust-lang/regex) | MIT OR Apache-2.0 | Matching typed and spoken input in the app |
| [`url`](https://github.com/servo/rust-url) | MIT OR Apache-2.0 | Checking that a link opens in the browser only when it is a web page |
| [`objc2-app-kit`](https://github.com/madsmtm/objc2) | MIT | The Dock icon and the menu bar icon on macOS |
| [`ksni`](https://github.com/iovxw/ksni) | Unlicense | The system tray icon and its menu on Linux |
| [`nix`](https://github.com/nix-rust/nix) | MIT | The benchmark's CPU time and peak memory on macOS |
| [`tract-onnx`](https://github.com/sonos/tract) | MIT OR Apache-2.0 | Running the downloaded Maia human play model |
| [`libloading`](https://github.com/nagisa/rust_libloading) | ISC | Loading libvosk into the speech recognition helper |
| [`windows-sys`](https://github.com/microsoft/windows-rs), `windows` | MIT OR Apache-2.0 | Windows' reduce-motion setting, keeping the core service's pipe to your own account, and the system tray icon and login shortcut |
| [`windows-registry`](https://github.com/microsoft/windows-rs) | MIT OR Apache-2.0 | Reading whether Windows allows microphone access |

## Game review method

Game review (`crates/kchess-domain/src/records/review.rs`) follows the method Lichess publishes in
[lichess-org/lila](https://github.com/lichess-org/lila) (AGPL-3.0-or-later): its winning-chance
curve, the thresholds for inaccuracies, mistakes and blunders (including its forced-mate rules),
and its accuracy formula. The formulas are reimplemented here; no lila code is copied. Analysis
fetched from Lichess for a game comes from the Lichess API.

How a game divides into opening, middlegame and endgame (`crates/kchess-domain/src/review.rs`)
follows the divider in [lichess-org/scalachess](https://github.com/lichess-org/scalachess) (MIT):
its piece counts, back-rank test and mixedness score are reimplemented here, and its own test
games check the result.

## Voice model preparation

The core verifies the downloaded speech model against its pinned SHA-256 and unpacks it with
`flate2` and `tar` (listed above) on first use.

## Assets

| Asset                                                      | Source and license                                                                                                                                                                                                                           |
| ---------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Board themes (`apps/gpui/assets/boards/`)           | [lichess-org/lila](https://github.com/lichess-org/lila) — AGPL-3.0-or-later; authors: the lila contributors and pirouetti                                                                                                                    |
| Move and notification sounds                               | [lichess-org/lila](https://github.com/lichess-org/lila) `public/sound` (Standard, Piano, NES, SFX and Futuristic) — AGPL-3.0-or-later                                                                                                                                          |
| Game end, berserk and explosion sounds (`crates/kchess-ui-audio/src/sound/synth.rs`) | Original sounds by the KChess authors, made from tones and noise in code at run time (no recording) — GPL-3.0-or-later like the code |
| Chess pieces (`apps/gpui/assets/pieces/`)           | [lichess-org/lila](https://github.com/lichess-org/lila) `public/piece` — 15 sets, each under a GPL-compatible license, listed in `apps/gpui/assets/ATTRIBUTION.md`                                                                    |
| App color themes (`crates/kchess-domain/data/themes.json`) | [openchamber/openchamber](https://github.com/openchamber/openchamber) built-in themes — MIT; colors only, credits in `apps/gpui/assets/ATTRIBUTION.md`                                                                                |
| Chess and variant icons (`tooling/xtask/icons/`)            | Original artwork by the KChess authors, drawn in the Fluent icons' style for what that set has no icon for — GPL-3.0-or-later like the code |
| App icon (`apps/gpui/build/`, `apps/gpui/assets/`)         | Original artwork by the KChess authors, generated by `cargo xtask app-icon` — GPL-3.0-or-later like the code                                                                                                                                   |
| Opening names (`crates/kchess-domain/data/openings.json`)  | [lichess-org/chess-openings](https://github.com/lichess-org/chess-openings) — CC0-1.0 (public domain)                                                                                            |
| Lessons and endgame lessons (`crates/kchess-domain/data/lessons.json`) | Original text and positions by the KChess authors — GPL-3.0-or-later like the code; the topics follow lichess.org/learn and lichess.org/practice, whose lesson text and positions are not used. Saavedra's 1895 study and Réti–Tartakower, Vienna 1910, are in the public domain |
| Famous games (`crates/kchess-page-practice/src/classics.rs`)    | The games of Wikipedia's [List of chess games](https://en.wikipedia.org/wiki/List_of_chess_games) that have an article of their own, grouped by its eras, with the moves as each game's article gives them — [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/) by the Wikipedia contributors; the selection and move text are adapted (PGN headers added) and stay under CC BY-SA 4.0 |

| Endgame tablebases (downloaded on request into the profile's `tablebases` folder; four small tables in `crates/kchess-core-store/src/tablebase/fixtures/` for its tests) | The Syzygy tables of up to five pieces, by Ronald de Man's generator, from Lichess's mirror ([tablebase.lichess.ovh](https://tablebase.lichess.ovh/tables/standard/)); each file is checked against the mirror's SHA-256 |
| Puzzle database (downloaded on request, sampled into `puzzles.db`) | [database.lichess.org](https://database.lichess.org/#puzzles) — CC0 (public domain); the puzzles, their themes and opening tags come from Lichess games and the Lichess puzzle community |

More detail is in [`apps/gpui/assets/ATTRIBUTION.md`](apps/gpui/assets/ATTRIBUTION.md).

## Content fetched at runtime

Opening pages show the Wikibooks
[Chess Opening Theory](https://en.wikibooks.org/wiki/Chess_Opening_Theory) page of the line,
if it has one. The text is under
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/) by the Wikibooks contributors.
It is not bundled: the core fetches it as plain text when an opening page opens and caches
it with the explorer's saved lookups. It is shown as an excerpt (the page's title line,
editing notes and reference sections are left out), marked as such, with links to the source
page and the licence. Opening popularity comes from the Lichess opening explorer API.

## Stockfish

The bundled engine is an unmodified official Stockfish build, fetched from the Stockfish release
page when KChess is packaged and verified against the SHA-256 digest GitHub publishes, as the
app's own engine download is. Its source is available from
<https://github.com/official-stockfish/Stockfish>.

## Fairy-Stockfish

The variant engine is Fairy-Stockfish, compiled from its source at the commit pinned in
`tooling/xtask/src/pinned.rs` when KChess is packaged (`cargo xtask fairy-stockfish`), the source
archive verified against its pinned SHA-256. It is built unmodified and without a neural
network. Its source is available from <https://github.com/fairy-stockfish/Fairy-Stockfish>.

## AppImage runtime

The Linux AppImage starts with the AppImage type-2 runtime, the launcher that mounts the app and
runs it, by the AppImage project under the MIT license. It is the unmodified official
`runtime-x86_64` of the release pinned in `tooling/xtask/src/pinned.rs`, verified when KChess is
packaged against its pinned SHA-256. It is linked statically with musl libc (MIT), libfuse
(LGPL-2.1), squashfuse (BSD-2-Clause), zstd (BSD-3-Clause) and zlib (zlib license), as its
[license file](https://github.com/AppImage/type2-runtime/blob/main/LICENSE) lists; its source and build scripts are at <https://github.com/AppImage/type2-runtime>.

## Offline voice recognition

The speech recognition helper (`crates/kchess-voice`) loads `libvosk`, the official prebuilt
[Vosk](https://github.com/alphacep/vosk-api) library by Alpha Cephei Inc. and contributors
(Apache-2.0), which includes [Kaldi](https://github.com/kaldi-asr/kaldi) and
[OpenFst](https://www.openfst.org) (Apache-2.0). KChess ships it unchanged from the Vosk
release archives, each pinned by version and SHA-256 in `tooling/xtask/src/pinned.rs` (of the
macOS library only the arm64 slice is kept). On Windows, libvosk needs the
MinGW-w64 runtime beside it: `libstdc++-6.dll` and `libgcc_s_seh-1.dll` (GPL-3.0 with the GCC
Runtime Library Exception) and `libwinpthread-1.dll` (MIT and BSD-3-Clause), from the same
archive. Attribution and the Apache license ship beside the helper (`voice/NOTICE.txt`,
`voice/APACHE-2.0.txt`). KChess's voice parser, microphone worklet, helper and UI are original
code; no Lichess voice application code is copied.

The optionally downloaded `vosk-model-small-en-us-0.15` model is from
[Alpha Cephei's model catalog](https://alphacephei.com/vosk/models) and is Apache-2.0.
Its official ZIP archive's SHA-256 is pinned in `crates/kchess-core-voice/src/voice/mod.rs`.
The app verifies this digest on download and unpacks the unchanged model files into the
app's data folder, recording each file's SHA-256; the cached files are verified before reuse.

## Human-like play

The optionally downloaded Maia-3 model (`maia3-5m`) is by the
[Computational Social Science Lab](https://github.com/CSSLab/maia3) of the University of Toronto
and is AGPL-3.0, in the ONNX form published by
[bqrio on Hugging Face](https://huggingface.co/bqrio/maia3-onnx). KChess does not ship it: it is
downloaded unchanged when you ask for it, checked against the size and SHA-256 pinned in
`crates/kchess-upstream/src/human_model.rs`, and run by
[tract](https://github.com/sonos/tract) (MIT OR Apache-2.0).

## Not affiliated

KChess is not affiliated with or endorsed by Lichess or the Stockfish team.

## Development and verification tooling

Development-only crates (`cargo xtask`, test-only dependencies such as `regex-syntax`) and the
tools CI installs (`cargo-llvm-cov`, NSIS, appimagetool, cargo-fuzz) do not ship in KChess;
only the AppImage runtime appimagetool embeds does (above).
