use std::fmt;

use crate::said::{self, Said};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    IllegalSetup,
    IllegalReviewStart,
    InvalidLessonPosition,
    InvalidDrillPosition,
    ClockOutOfRange,
    RepertoireNameLength,
    RepertoireLineNotUci,
    TooManyRepertoires,
    VariantNotPractised,
    PracticeLineUnplayable,
    SessionNotSavable,
    NoSuchBoardRow,
    UnknownPieceRole,
}

impl Refusal {
    pub fn said(self) -> Said {
        match self {
            Refusal::IllegalSetup => said::THE_SETUP_IS_NOT_A_LEGAL_POSITION,
            Refusal::IllegalReviewStart => said::THE_REVIEWS_START_IS_NOT_A_LEGAL_POSITION,
            Refusal::InvalidLessonPosition => Said::data("Invalid lesson position."),
            Refusal::InvalidDrillPosition => Said::data("Invalid drill position."),
            Refusal::ClockOutOfRange => said::A_CLOCK_IS_0_TO_180_MINUTES,
            Refusal::RepertoireNameLength => said::A_REPERTOIRES_NAME_MUST_BE_1_TO,
            Refusal::RepertoireLineNotUci => said::CHECK_A_REPERTOIRE_LINE_MUST_BE_ITS_UCI_MOVES,
            Refusal::TooManyRepertoires => said::TOO_MANY_REPERTOIRES_ARE_SCHEDULED,
            Refusal::VariantNotPractised => said::ONLY_CHESS_AND_CHESS960_ARE_PRACTISED,
            Refusal::PracticeLineUnplayable => said::A_MOVE_IN_THIS_LINE_CANT_BE_PLAYED,
            Refusal::SessionNotSavable => said::THIS_SESSION_CANNOT_BE_SAVED,
            Refusal::NoSuchBoardRow => Said::data("the board has no such row"),
            Refusal::UnknownPieceRole => Said::data("unknown piece role"),
        }
    }

    pub fn message(self) -> String {
        self.said().english()
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for Refusal {}

impl From<Refusal> for Said {
    fn from(refusal: Refusal) -> Said {
        refusal.said()
    }
}

impl From<Refusal> for String {
    fn from(refusal: Refusal) -> String {
        refusal.message()
    }
}

#[cfg(test)]
mod tests {
    use super::Refusal;
    use crate::said;

    #[test]
    fn a_refusal_reads_as_its_message() {
        assert_eq!(
            Refusal::SessionNotSavable.to_string(),
            said::THIS_SESSION_CANNOT_BE_SAVED.english()
        );
        assert_eq!(
            String::from(Refusal::IllegalSetup),
            Refusal::IllegalSetup.message()
        );
    }

    #[test]
    fn a_refusal_carries_its_message_id() {
        assert_eq!(
            said::Said::from(Refusal::TooManyRepertoires),
            said::TOO_MANY_REPERTOIRES_ARE_SCHEDULED
        );
    }
}
