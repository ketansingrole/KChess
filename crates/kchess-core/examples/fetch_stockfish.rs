#![allow(
    clippy::disallowed_types,
    reason = "the core reads Lichess and Chess.com, and keeps the profile, as JSON; what it answers is typed by `core_api!`"
)]

use kchess_contracts::CoreEvent;
use std::path::PathBuf;
use std::process::ExitCode;

use kchess_core::host::{Host, Level};
use kchess_core_engine::engine::managed::{ManagedLocation, install_managed_engine};

struct Stderr;

impl Host for Stderr {
    fn log(&self, level: Level, scope: &str, message: &str) {
        if level != Level::Debug {
            eprintln!("[{scope}] {message}");
        }
    }

    fn emit(&self, _event: CoreEvent) {}
}

fn failure(error: &kchess_contracts::CoreError) -> String {
    match &error.detail {
        Some(detail) => format!("{} ({detail})", error.message),
        None => error.message.clone(),
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let Some(dir) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("usage: fetch_stockfish <folder>");
        return ExitCode::FAILURE;
    };
    let mut location = ManagedLocation::shipped(dir);
    location.github_token = ["GH_TOKEN", "GITHUB_TOKEN"]
        .into_iter()
        .find_map(|name| kchess_host::env::var(name).filter(|token| !token.is_empty()));
    match install_managed_engine(&Stderr, &location).await {
        Ok(result) => {
            eprintln!(
                "Stockfish {}{}",
                result.version,
                if result.updated {
                    " downloaded"
                } else {
                    " already there"
                }
            );
            println!("{}", result.path.display());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("Could not fetch Stockfish: {}", failure(&error));
            ExitCode::FAILURE
        }
    }
}
