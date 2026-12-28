use kchess_ui::text;
use kchess_ui_nav::page::{ActionInfo, ActionRole, PageAction, PageKey};

use crate::RushAction;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Hint,
    Solution,
    Flip,
    CopyFen,
    Analyse,
    Next,
    Rush(RushAction),
}

pub const KEYS: &[PageKey<Action>] = &[
    PageKey {
        action: Action::Hint,
        keys: &["h"],
        shown: text::Message::verbatim("H"),
        does: text::puzzles::HINT,
    },
    PageKey {
        action: Action::Solution,
        keys: &["s"],
        shown: text::Message::verbatim("S"),
        does: text::puzzles::SOLUTION,
    },
    PageKey {
        action: Action::Analyse,
        keys: &["a"],
        shown: text::Message::verbatim("A"),
        does: text::puzzles::ANALYSE_A_FINISHED_PUZZLE,
    },
];

impl PageAction for Action {
    fn info(&self) -> ActionInfo {
        let (id, label, glyph, keywords) = match self {
            Action::Hint => ("hint", text::puzzles::HINT, "lightbulb", "clue help"),
            Action::Solution => (
                "solution",
                text::puzzles::SOLUTION,
                "eye",
                "show answer give up",
            ),
            Action::Flip => return ActionInfo::flip("puzzle:flip"),
            Action::CopyFen => {
                return ActionInfo::new(
                    "puzzle:copy-fen",
                    text::puzzles::COPY_FEN,
                    "copy",
                    "position clipboard",
                )
                .role(ActionRole::Copy);
            }
            Action::Analyse => (
                "analyse",
                text::PAGE_ANALYSIS,
                "microscope",
                "analyse study review",
            ),
            Action::Next => (
                "next",
                text::puzzles::NEXT_PUZZLE,
                "arrow-right",
                "another skip",
            ),
            Action::Rush(action) => match action {
                RushAction::Start => (
                    "rush-start",
                    text::puzzles::START_RUN,
                    "play",
                    "storm streak rush begin",
                ),
                RushAction::Skip => (
                    "rush-skip",
                    text::puzzles::SKIP_PUZZLE,
                    "skip-forward",
                    "pass",
                ),
                RushAction::End => (
                    "rush-end",
                    text::puzzles::END_RUN,
                    "flag",
                    "stop finish quit",
                ),
                RushAction::Again => (
                    "rush-again",
                    text::puzzles::PLAY_AGAIN,
                    "rotate-ccw",
                    "restart retry",
                ),
                RushAction::Back => (
                    "rush-back",
                    text::puzzles::BACK_TO_MODES,
                    "arrow-left",
                    "menu",
                ),
            },
        };
        ActionInfo::new(format!("puzzle:{id}"), label, glyph, keywords)
    }
}
