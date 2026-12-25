#![cfg_attr(not(test), warn(clippy::too_many_lines))]

use kchess_hack as _;

mod app;
mod app_icon;
mod bench;
mod beta_guard;
#[cfg(test)]
mod boundaries;
mod calls_corpus;
mod check;
mod ci_times;
mod comments;
mod deb;
mod deltas;
#[cfg(test)]
mod dependencies;
mod electron_step;
mod engines;
mod fairy;
mod gpui_lints;
mod hack;
mod icons;
mod keep_queued;
mod licenses;
#[cfg(test)]
mod logs;
mod members;
mod package;
mod pinned;
mod pins;
mod privacy_policy;
mod queue_tested;
mod release;
mod review_guard;
mod runner_retry;
mod scheduled_report;
mod slow;
mod source_check;
mod store_notes;
mod sums;
mod superseded;
mod sweep;
mod update_key;
mod upgrades;
mod util;
mod voice;
mod wire_schema;
#[cfg(test)]
mod wording;
#[cfg(test)]
mod workflows;
mod worktrees;

use std::path::Path;
use std::process::ExitCode;

type Run = fn(&[String]) -> util::Result;

struct Command {
    name: &'static str,
    forms: &'static [(&'static str, &'static str)],
    run: Run,
}

fn first<'a>(rest: &'a [String], missing: &str) -> Result<&'a Path, String> {
    rest.first()
        .map(Path::new)
        .ok_or_else(|| missing.to_owned())
}

const COMMANDS: &[Command] = &[
    Command {
        name: "app",
        forms: &[(
            "[--profile <dir>] [--watch] [--stop] [-- <app arguments>]",
            "Build and start the app in the background on a scratch profile (.data/gpui-profile) \
             with a native Stockfish; print its pid. --watch stays in the foreground and rebuilds \
             and restarts it on every save, back on the same page",
        )],
        run: |rest| {
            sweep::build_folder(false)?;
            app::run(rest)
        },
    },
    Command {
        name: "bench",
        forms: &[
            (
                "--build <label>=<binary>… [--runs 5] [--seconds 30] [--scenarios a,b] [--out <file>]",
                "The app's frame benchmarks for builds made with \
                 `cargo build --release -p kchess-gpui --features bench`, alternating run by run \
                 on fresh profiles; prints each scenario's medians",
            ),
            (
                "--build <new>=<binary> --build <base>=<binary> … --fail-above <ratio>",
                "Also fail when a scenario's frames cost over <ratio> times as much on the first \
                 build as on the last, or a scenario drew no frames",
            ),
            (
                "--build <label>=<binary> --budgets",
                "Also fail when the first build launches, answers a move or opens a page over its \
                 budget: the window in 500 ms, ready in 2 s, a move drawn in 50 ms, a page in \
                 100 ms (docs/adr/0216-performance-budgets-and-the-real-window.md). Any run of `window-resize` fails \
                 when the window's content falls under the smallest its interface size allows",
            ),
        ],
        run: bench::run,
    },
    Command {
        name: "check",
        forms: &[(
            "[--without-app-tests]",
            "Everything a push to main must pass: format, lints, notices, release metadata and \
             the Rust tests (under the coverage gate when cargo-llvm-cov is installed)",
        )],
        run: check::check,
    },
    Command {
        name: "ui-tests",
        forms: &[(
            "",
            "The tests of the app's UI crates, which `check --without-app-tests` leaves out, \
             under their own coverage gate when cargo-llvm-cov is installed (CI's gpui job on \
             Linux)",
        )],
        run: check::ui_tests,
    },
    Command {
        name: "check-fast",
        forms: &[
            (
                "",
                "Format, lints and the tests of the packages changed since main",
            ),
            (
                "--slow [--repeat <n>]",
                "The same, its tests run as on a CI runner (a few slow cores, KCHESS_CORES=2), \
                 then the tests changed since main <n> times over (10)",
            ),
        ],
        run: check::fast,
    },
    Command {
        name: "hack",
        forms: &[(
            "",
            "Write what a dependency change leaves `check` refusing: the workspace hack and the \
             lock (cargo-hakari), Dependabot's hold list and the fuzz targets' lock; then check \
             them (CI runs it on Dependabot's crate updates)",
        )],
        run: |_| hack::write(),
    },
    Command {
        name: "scope",
        forms: &[(
            "<base>",
            "Print code= (more than documents changed), build= (a file the workspace is built \
             or linted from changed, or a workflow), packaging= (a file packages are made from \
             changed), rust-caches= (what main's Rust caches are restored by changed) and macos= (a \
             file only macOS builds changed) for the commits since <base> (CI's changes job)",
        )],
        run: check::scope,
    },
    Command {
        name: "queue-tested",
        forms: &[(
            "<tree>",
            "Print tested=true when a merge queue run of CI passed the app's and the headless \
             tests on every platform for the git tree <tree>, else tested=false (CI's changes \
             job, on a push to main)",
        )],
        run: queue_tested::run,
    },
    Command {
        name: "macos-passed",
        forms: &[(
            "<tree>",
            "Print gpui-macos-passed= and headless-macos-passed=, true for each macOS job that \
             already passed for the git tree <tree> in a merge queue run of CI that failed only \
             for want of a runner (CI's changes job, in the merge queue)",
        )],
        run: queue_tested::macos,
    },
    Command {
        name: "ci-times",
        forms: &[(
            "[--days <n>]",
            "How long CI took over the last n days (7), job by job, the tests that failed on main \
             or on more than one branch, those that failed and then passed on the same \
             commit, and why each green run took more than one attempt, as Markdown (the weekly \
             CI times workflow)",
        )],
        run: ci_times::run,
    },
    Command {
        name: "runner-retry",
        forms: &[(
            "<run-id> <attempt>",
            "Try a failed CI, App Store publish or scheduled run again when its only failures are \
             jobs GitHub found no runner for: run them again, or queue a merge queue batch's \
             pull requests again (the Runner retry workflow)",
        )],
        run: runner_retry::run,
    },
    Command {
        name: "scheduled-report",
        forms: &[(
            "<name> <run-id> [--greens <n>]",
            "Keep the issue “Scheduled run failing: <name>” for a scheduled run: open it or add \
             to it when a job of the run did not pass, naming each job's failed tests or step, \
             and close it once <n> scheduled runs (1) passed in a row; a run that Runner retry \
             will run again writes nothing (the scheduled-report action)",
        )],
        run: scheduled_report::run,
    },
    Command {
        name: "keep-queued",
        forms: &[(
            "",
            "Keep the owner's pull requests in the merge queue: merge main into each that \
             conflicts with it when only the comment baseline and the ADR index conflict (else \
             ask for a person once, labelled `needs-merge`), and queue again once one dequeued \
             for checks not shown to be its own while its CI is green (the Keep queued workflow)",
        )],
        run: keep_queued::run,
    },
    Command {
        name: "sweep",
        forms: &[(
            "[--dry-run]",
            "Delete what the build folder keeps of builds no current one uses, and on macOS the \
             object files no program uses (`check`, `check-fast` and `app` do it first), then \
             the build folders of other worktrees nobody is building in: merged into main and idle \
             2 h, idle 3 days, or any while under 50 GB is free; refuses below 15 GB free; \
             --dry-run says how much would go. CARGO_TARGET_DIR picks the build",
        )],
        run: |rest| sweep::build_folder(has_flag(rest, "--dry-run")),
    },
    Command {
        name: "pre-push",
        forms: &[(
            "",
            "The Git pre-push hook (.githooks/pre-push): `check` before a push to main",
        )],
        run: |_| check::pre_push(),
    },
    Command {
        name: "install-hooks",
        forms: &[("", "Point Git at .githooks")],
        run: |_| check::install_hooks(),
    },
    Command {
        name: "release-version",
        forms: &[(
            "",
            "Set the next YEAR.MONTH.COUNTER release in Cargo.toml (fetches tags)",
        )],
        run: |_| release::next(),
    },
    Command {
        name: "release-verify",
        forms: &[(
            "[--github-output]",
            "Check the release version (and, on a tag build, the tag), and that CI ran and passed \
             every job for HEAD; --github-output gives packaging the verified CI run's artifacts",
        )],
        run: |rest| release::verify_release(has_flag(rest, "--github-output")),
    },
    Command {
        name: "attach-draft-release",
        forms: &[(
            "<dir>",
            "Attach a tag build's packages to its draft release (CI)",
        )],
        run: |rest| {
            release::attach_draft(Path::new(rest.first().map_or("packages", String::as_str)))
        },
    },
    Command {
        name: "update-key",
        forms: &[(
            "<secret file>",
            "Make the release key: the secret to <secret file>, the public half to \
             apps/gpui/update-key.pub",
        )],
        run: |rest| {
            update_key::generate(first(
                rest,
                "update-key needs the file to write the secret key to.",
            )?)
        },
    },
    Command {
        name: "sums",
        forms: &[(
            "<dir>",
            "Write <dir>/SHA256SUMS.txt for every other file in <dir> (release CI)",
        )],
        run: |rest| {
            sums::run(first(
                rest,
                "sums needs the folder of the release's files.",
            )?)
        },
    },
    Command {
        name: "testflight-has",
        forms: &[(
            "<groups.json> <group>",
            "Print the group if asc's answer has the build in it already (App Store CI)",
        )],
        run: beta_guard::run,
    },
    Command {
        name: "app-store-review",
        forms: &[(
            "<versions.json> <submissions.json>",
            "Print the version App Review already has, from asc's answers (App Store CI)",
        )],
        run: review_guard::run,
    },
    Command {
        name: "store-notes",
        forms: &[(
            "<in> <out>",
            "Write release notes <in> as the plain text App Store Connect takes (App Store CI)",
        )],
        run: store_notes::run,
    },
    Command {
        name: "sign-sums",
        forms: &[(
            "<file>",
            "Sign a release's SHA256SUMS.txt into SHA256SUMS.txt.sig beside it with \
             KCHESS_UPDATE_SIGNING_KEY (CI)",
        )],
        run: |rest| update_key::sign(first(rest, "sign-sums needs the checksums file.")?),
    },
    Command {
        name: "download-release-snap",
        forms: &[("", "Fetch and verify the published release's Snap (CI)")],
        run: |_| release::download_snap(),
    },
    Command {
        name: "electron-step",
        forms: &[(
            "[dir]",
            "Check the frozen stepping-stone release's installers and write the latest*.yml that \
             send Electron installs to them (release CI)",
        )],
        run: |rest| {
            electron_step::write(Path::new(rest.first().map_or("packages", String::as_str)))
        },
    },
    Command {
        name: "notices",
        forms: &[(
            "",
            "Check THIRD_PARTY_NOTICES.md names every shipped dependency",
        )],
        run: |_| licenses::check_notices(),
    },
    Command {
        name: "calls-corpus",
        forms: &[(
            "",
            "Record the tests' core calls and keep a sample of each method's JSON \
             (kchess-contracts/tests/calls_corpus.json)",
        )],
        run: |_| calls_corpus::write(),
    },
    Command {
        name: "comment-baseline",
        forms: &[(
            "",
            "Write again the comment lines each Rust file may hold \
             (tooling/xtask/comment-baseline.txt), after removing comments",
        )],
        run: comments::write_baseline,
    },
    Command {
        name: "privacy-policy",
        forms: &[(
            "",
            "Write again the privacy policy's list of the addresses KChess connects to, from the \
             core's sources (apps/gpui/help/privacy-hosts.md and site/privacy.html)",
        )],
        run: |_| privacy_policy::write(),
    },
    Command {
        name: "wire-schema",
        forms: &[(
            "",
            "Write again the JSON Schema of what crosses the core service's socket \
             (kchess-contracts/wire_schema.json)",
        )],
        run: |_| wire_schema::write(),
    },
    Command {
        name: "app-icon",
        forms: &[(
            "",
            "Draw the app icon in every size and format the app needs",
        )],
        run: |_| app_icon::write(),
    },
    Command {
        name: "lints",
        forms: &[(
            "",
            "Find the GPUI mistakes that compile and fail at run time",
        )],
        run: |_| gpui_lints::check(&util::root()),
    },
    Command {
        name: "icons",
        forms: &[(
            "[--check]",
            "Write the icons the app names (or check they match)",
        )],
        run: |rest| {
            if has_flag(rest, "--check") {
                icons::check()
            } else {
                icons::write()
            }
        },
    },
    Command {
        name: "licenses",
        forms: &[(
            "<file>",
            "Write the license texts of every crate compiled into the app",
        )],
        run: |rest| licenses::write(first(rest, "licenses needs the file to write.")?),
    },
    Command {
        name: "voice-runtime",
        forms: &[(
            "[profile]",
            "Stage the speech helper with libvosk (target/voice-runtime)",
        )],
        run: |rest| voice::stage(rest.first().map_or("release", String::as_str)).map(|_| ()),
    },
    Command {
        name: "fairy-stockfish",
        forms: &[(
            "",
            "Build the pinned Fairy-Stockfish, the variant engine (target/fairy-stockfish/bin); \
             print its path",
        )],
        run: |_| fairy::build().map(|path| println!("{}", path.display())),
    },
    Command {
        name: "engines",
        forms: &[(
            "[--github-env] <stockfish folder>",
            "Fetch Stockfish into the folder and build Fairy-Stockfish, unless both are there; \
             print KCHESS_ENGINE_PATH and KCHESS_VARIANT_ENGINE_PATH, or add them to $GITHUB_ENV \
             (CI)",
        )],
        run: engines::run,
    },
    Command {
        name: "package",
        forms: &[(
            "[--skip-build|--build-only] [--snap|--mas]",
            "Package the app for this machine (apps/gpui/dist): .dmg and .zip, the NSIS \
             installer, or the AppImage and .deb; --snap adds the Snap, --mas the Mac App Store's \
             .pkg (apps/gpui/dist/mas); --build-only only compiles what packaging ships (CI's \
             package cache)",
        )],
        run: package::run,
    },
    Command {
        name: "package-binaries",
        forms: &[(
            "<export|restore> <archive>",
            "Pass the already built release executables from CI to the packager",
        )],
        run: package::binaries::run,
    },
    Command {
        name: "deltas",
        forms: &[
            (
                "[dir]",
                "Write the update patches to this release's packages in [dir] (apps/gpui/dist) \
                 from the latest published releases (release CI)",
            ),
            (
                "--from <old package> <new package> [--stage <out>]",
                "Write the one patch between two packages, beside the new one; --stage then \
                 stages a Windows patch over the old installer's files as --apply does (the \
                 Windows upgrade test)",
            ),
            (
                "--apply <patch> <installed folder> <out>",
                "Stage a Windows patch with the updater's own code: <out>/files and the \
                 installer beside them",
            ),
            (
                "--previous-windows-release <version>",
                "Print the newest published tag with a Windows installer older than <version>",
            ),
        ],
        run: deltas::run,
    },
    Command {
        name: "pins",
        forms: &[(
            "--check [--report <file>]",
            "Fail when a pinned download (tooling/xtask/src/pinned.rs) has a newer release than its pin, naming \
             both; the weekly Pins workflow runs it",
        )],
        run: pins::run,
    },
    Command {
        name: "source-check",
        forms: &[(
            "",
            "Fail when a third-party download (crates/kchess-upstream/src/sources.rs) no longer \
             serves what KChess reads, naming the source and its owner; the weekly Sources \
             workflow runs it",
        )],
        run: source_check::run,
    },
];

const COLUMN: usize = 24;
const WIDTH: usize = 100;

fn has_flag(rest: &[String], flag: &str) -> bool {
    rest.iter().any(|arg| arg == flag)
}

fn help() -> String {
    help_of(COMMANDS)
}

fn help_of(commands: &[Command]) -> String {
    let mut out = String::from("cargo xtask <command>\n\n");
    for command in commands {
        for (usage, about) in command.forms {
            let call = format!("  {} {usage}", command.name);
            let call = call.trim_end();
            let mut line = if call.len() < COLUMN {
                format!("{call:COLUMN$}")
            } else {
                out.push_str(call);
                out.push('\n');
                " ".repeat(COLUMN)
            };
            let mut empty = true;
            for word in about.split_whitespace() {
                if !empty && line.len() + 1 + word.len() > WIDTH {
                    out.push_str(&line);
                    out.push('\n');
                    line = " ".repeat(COLUMN);
                    empty = true;
                }
                if !empty {
                    line.push(' ');
                }
                line.push_str(word);
                empty = false;
            }
            out.push_str(&line);
            out.push('\n');
        }
    }
    out
}

#[allow(unsafe_code)]
fn forget_package_variables() {
    let keys: Vec<std::ffi::OsString> = std::env::vars_os()
        .map(|(key, _)| key)
        .filter(|key| {
            key.to_str()
                .is_some_and(kchess_testkit::build::is_package_variable)
        })
        .collect();
    for key in keys {
        // SAFETY: `main` calls this first, before xtask starts any thread, so nothing else reads
        // or writes the environment meanwhile.
        unsafe { std::env::remove_var(key) };
    }
}

fn main() -> ExitCode {
    forget_package_variables();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rest = args.get(1..).unwrap_or_default();
    let result = match args.first().map(String::as_str) {
        None | Some("help" | "--help" | "-h") => {
            print!("{}", help());
            Ok(())
        }
        Some(name) => match COMMANDS.iter().find(|command| command.name == name) {
            Some(command) => (command.run)(rest),
            None => Err(format!("Unknown command {name}. Run `cargo xtask help`.")),
        },
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(cause) => {
            eprintln!("[xtask] {cause}");
            ExitCode::FAILURE
        }
    }
}
