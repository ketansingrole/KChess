use std::fmt;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

impl Level {
    pub fn name(self) -> &'static str {
        match self {
            Level::Debug => "debug",
            Level::Info => "info",
            Level::Warn => "warn",
            Level::Error => "error",
        }
    }
}

pub use kchess_domain::misc::constants::ErrorKind;

use crate::said::{self, Said};

#[derive(Debug, Clone)]
pub struct CoreError {
    pub message: String,
    pub said: Said,
    pub aborted: bool,
    pub kind: Option<ErrorKind>,
    pub detail: Option<String>,
    cause: Option<Arc<dyn std::error::Error + Send + Sync + 'static>>,
}

impl PartialEq for CoreError {
    fn eq(&self, other: &CoreError) -> bool {
        self.message == other.message
            && self.aborted == other.aborted
            && self.kind == other.kind
            && self.detail == other.detail
    }
}

impl Eq for CoreError {}

impl CoreError {
    pub fn new(said: impl Into<Said>) -> CoreError {
        let said = said.into();
        CoreError {
            message: said.english(),
            said,
            aborted: false,
            kind: None,
            detail: None,
            cause: None,
        }
    }

    pub fn aborted(said: impl Into<Said>) -> CoreError {
        CoreError {
            aborted: true,
            ..CoreError::new(said)
        }
    }

    #[must_use]
    pub fn with_kind(mut self, kind: ErrorKind) -> CoreError {
        self.kind = Some(kind);
        self
    }

    #[must_use]
    pub fn with_detail(mut self, detail: impl std::fmt::Display) -> CoreError {
        self.detail = Some(format!("{detail:#}"));
        self
    }

    #[must_use]
    pub fn with_cause(
        mut self,
        cause: impl std::error::Error + Send + Sync + 'static,
    ) -> CoreError {
        self.detail = Some(chain(&cause));
        self.cause = Some(Arc::new(cause));
        self
    }

    #[must_use]
    pub fn with_message(mut self, said: impl Into<Said>) -> CoreError {
        self.said = said.into();
        self.message = self.said.english();
        self
    }

    pub fn wrap(said: impl Into<Said>, err: impl std::fmt::Display) -> CoreError {
        CoreError::new(said).with_detail(err)
    }

    pub fn caused_by(
        said: impl Into<Said>,
        cause: impl std::error::Error + Send + Sync + 'static,
    ) -> CoreError {
        let mut said = said.into();
        if let Some(reason) = file_system_reason(&cause)
            && !said.english().contains(&reason.english())
        {
            said = said::with_reason(said, reason);
        }
        CoreError::new(said).with_cause(cause)
    }

    #[must_use]
    pub fn with_rollback_failure(self, rollback: impl std::fmt::Display) -> CoreError {
        self.with_failed_step("rollback", rollback)
    }

    #[must_use]
    pub fn with_failed_step(mut self, step: &str, failure: impl std::fmt::Display) -> CoreError {
        let failed = format!("{step} failed: {failure:#}");
        self.detail = Some(match self.detail.take() {
            Some(detail) => format!("{detail}; {failed}"),
            None => failed,
        });
        self
    }
}

impl CoreError {
    pub fn is_transient(&self) -> bool {
        !self.aborted
            && matches!(
                self.kind,
                Some(
                    ErrorKind::Offline
                        | ErrorKind::TimedOut
                        | ErrorKind::Unavailable
                        | ErrorKind::RateLimited
                )
            )
    }

    pub fn is_unanswered(&self) -> bool {
        !self.aborted && matches!(self.kind, Some(ErrorKind::Offline | ErrorKind::TimedOut))
    }

    pub fn may_have_been_done(&self) -> bool {
        self.is_transient() && self.kind != Some(ErrorKind::RateLimited)
    }
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)?;
        match &self.detail {
            Some(detail) if f.alternate() => write!(f, " ({detail})"),
            _ => Ok(()),
        }
    }
}

impl std::error::Error for CoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.cause
            .as_deref()
            .map(|cause| cause as &(dyn std::error::Error + 'static))
    }
}

fn chain(error: &(dyn std::error::Error + 'static)) -> String {
    let mut text = format!("{error:#}");
    let mut next = error.source();
    while let Some(cause) = next {
        let words = format!("{cause:#}");
        if !words.is_empty() && !text.contains(&words) {
            text.push_str(": ");
            text.push_str(&words);
        }
        next = cause.source();
    }
    text
}

pub fn file_system_reason(error: &(dyn std::error::Error + 'static)) -> Option<Said> {
    let mut next = Some(error);
    while let Some(error) = next {
        if let Some(io) = error.downcast_ref::<std::io::Error>() {
            if let Some(reason) = io_kind_reason(io.kind()) {
                return Some(reason);
            }
            if let Some(reason) = io.get_ref().and_then(|inner| file_system_reason(inner)) {
                return Some(reason);
            }
        }
        next = error.source();
    }
    None
}

fn io_kind_reason(kind: std::io::ErrorKind) -> Option<Said> {
    use std::io::ErrorKind;
    Some(match kind {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => said::THE_DISK_IS_FULL,
        ErrorKind::PermissionDenied => said::KCHESS_ISNT_ALLOWED_TO_USE_THAT_FILE,
        ErrorKind::ReadOnlyFilesystem => said::THAT_DISK_IS_READ_ONLY,
        ErrorKind::NotFound => said::THE_FILE_OR_FOLDER_ISNT_THERE,
        ErrorKind::ResourceBusy | ErrorKind::ExecutableFileBusy => {
            said::ANOTHER_PROGRAM_IS_USING_THE_FILE
        }
        ErrorKind::FileTooLarge => said::THE_FILE_IS_TOO_LARGE_FOR_THAT,
        ErrorKind::InvalidFilename => said::THAT_NAME_ISNT_ALLOWED_THERE,
        ErrorKind::AlreadyExists => said::A_FILE_WITH_THAT_NAME_IS_ALREADY,
        _ => return None,
    })
}

pub type Result<T> = std::result::Result<T, CoreError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct Outer(std::io::Error);

    impl fmt::Display for Outer {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("could not write the page")
        }
    }

    impl std::error::Error for Outer {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(&self.0)
        }
    }

    fn nested() -> Outer {
        Outer(std::io::Error::new(
            std::io::ErrorKind::StorageFull,
            "no space left",
        ))
    }

    #[test]
    fn only_a_failure_for_now_is_transient_and_only_an_unanswered_one_may_have_been_done() {
        let transient = [
            ErrorKind::Offline,
            ErrorKind::TimedOut,
            ErrorKind::Unavailable,
            ErrorKind::RateLimited,
        ];
        for kind in ErrorKind::ALL.iter().copied() {
            let failed = CoreError::new(crate::said::Said::data("failed")).with_kind(kind);
            assert_eq!(failed.is_transient(), transient.contains(&kind), "{kind:?}");
            assert_eq!(
                failed.is_unanswered(),
                matches!(kind, ErrorKind::Offline | ErrorKind::TimedOut),
                "{kind:?}"
            );
            assert_eq!(
                failed.may_have_been_done(),
                transient.contains(&kind) && kind != ErrorKind::RateLimited,
                "{kind:?}"
            );
            let cancelled =
                CoreError::aborted(crate::said::Said::data("cancelled")).with_kind(kind);
            assert!(!cancelled.is_transient(), "{kind:?}");
            assert!(!cancelled.may_have_been_done(), "{kind:?}");
        }
        let unkinded = CoreError::new(crate::said::LICHESS_SENT_AN_UNREADABLE_RESPONSE);
        assert!(!unkinded.is_transient());
        assert!(!unkinded.may_have_been_done());
    }

    #[test]
    fn a_file_system_cause_says_why_and_what_to_do() {
        use std::io::{Error as Io, ErrorKind as Kind};
        let told = |kind: Kind| {
            CoreError::caused_by(crate::said::COULD_NOT_SAVE_THE_STUDY, Io::from(kind))
        };
        assert_eq!(
            told(Kind::PermissionDenied).message,
            "Could not save the study. KChess isn't allowed to use that file or folder. Check its \
             permissions, or choose another folder."
        );
        assert_eq!(
            told(Kind::NotFound).message,
            "Could not save the study. The file or folder isn't there: it may have been moved or \
             deleted."
        );
        assert_eq!(
            told(Kind::ReadOnlyFilesystem).message,
            "Could not save the study. That disk is read-only. Choose another folder."
        );
        assert_eq!(
            told(Kind::ResourceBusy).message,
            "Could not save the study. Another program is using the file. Close it, then try again."
        );
        assert_eq!(told(Kind::Other).message, "Could not save the study.");
        assert_eq!(
            CoreError::caused_by(crate::said::COULD_NOT_SAVE_THE_STUDY, Io::other(nested()))
                .message,
            "Could not save the study. The disk is full. Free some space, then try again."
        );
        assert_eq!(
            CoreError::caused_by(crate::said::COULD_NOT_SAVE_THE_STUDY, fmt::Error).message,
            "Could not save the study."
        );
        let said = "Could not save. The disk is full. Free some space, then try again.";
        assert_eq!(
            CoreError::caused_by(Said::data(said), Io::from(Kind::StorageFull)).message,
            said
        );
        assert_eq!(
            file_system_reason(&Io::from(Kind::ConnectionRefused)),
            None,
            "a network failure is explained by its own message"
        );
    }
}
