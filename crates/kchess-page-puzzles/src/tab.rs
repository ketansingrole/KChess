use kchess_ui::text;
use kchess_ui_app::prefs::{ViewPreference, ViewPreferences};
use kchess_ui_nav::page::{PageTab, TabInfo};

use crate::{PuzzlesPage, Tab};

impl PageTab<PuzzlesPage> for Tab {
    const ALL: &'static [Tab] = Tab::ALL;
    const KEPT: fn(&ViewPreferences) -> Option<Tab> = |prefs| prefs.puzzle_tab;
    const KEEP: fn(Option<Tab>) -> ViewPreference = ViewPreference::PuzzleTab;

    fn info(self) -> TabInfo {
        let (label, title, icon, keywords) = match self {
            Tab::Train => (
                text::NAV_TRAIN,
                text::puzzles::PUZZLE_TRAINING,
                "puzzle",
                "tactics solve themes motifs mate patterns",
            ),
            Tab::Daily => (
                text::puzzles::DAILY,
                text::puzzles::DAILY_PUZZLE,
                "calendar-days",
                "today",
            ),
            Tab::Sets => (
                text::puzzles::SETS,
                text::puzzles::PUZZLE_SETS,
                "repeat",
                "woodpecker repeat rounds same puzzles faster",
            ),
            Tab::Rush => (
                text::puzzles::STORM_STREAK_RUSH,
                text::puzzles::PUZZLE_STORM_STREAK_AND_RUSH,
                "zap",
                "timed race survival",
            ),
            Tab::Stats => (
                text::puzzles::LICHESS_STATS,
                text::puzzles::PUZZLE_STATS,
                "chart-column",
                "rating progress",
            ),
            Tab::History => (
                text::puzzles::PAST_PUZZLES,
                text::puzzles::PAST_PUZZLES,
                "history",
                "solved attempts puzzle history",
            ),
        };
        TabInfo {
            label: label.as_str(),
            title,
            icon,
            keywords,
        }
    }
}
