use std::io::Write as _;
use std::sync::OnceLock;

use kchess_contracts::Level;

pub(crate) type Sink = fn(Level, &str, &str);

static SINK: OnceLock<Sink> = OnceLock::new();

pub fn set(sink: Sink) {
    SINK.get_or_init(|| sink);
}

pub(crate) fn write(level: Level, scope: &str, message: &str) {
    match SINK.get() {
        Some(sink) => sink(level, scope, message),
        None => {
            writeln!(std::io::stderr(), "{} [{scope}] {message}", level.name()).ok();
        }
    }
}

pub(crate) trait ResultExt<T> {
    #[track_caller]
    fn warn_on_err(self) -> Option<T>;
}

impl<T, E: std::fmt::Display> ResultExt<T> for Result<T, E> {
    #[track_caller]
    fn warn_on_err(self) -> Option<T> {
        let at = std::panic::Location::caller();
        self.map_err(|error| {
            write(
                Level::Warn,
                "app",
                &format!("{error} (at {}:{})", at.file(), at.line()),
            )
        })
        .ok()
    }
}
