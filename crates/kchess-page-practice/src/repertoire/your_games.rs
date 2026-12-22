use gpui_kit::base::TestSupportExt as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::{DatabaseId, Side};
use kchess_contracts::error::CoreError;
use kchess_contracts::types::{GameDbRepertoireGames, GameDbRepertoireGap};
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::text;
use shakmaty::Color;

use super::check::{
    Step, Target, add_button, add_to_repertoire, answered, line_row, open_line, pending, sent,
    with_add,
};
use crate::core::AppCore;
use crate::loading::Loading;
use crate::theme::Palette;
use crate::widgets;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Whose {
    Yours,
    Player { database: String, name: String },
}

fn percent(points: f64, decided: u64) -> Option<String> {
    (decided > 0).then(|| widgets::format_percent(points * 100. / decided as f64))
}

pub(crate) fn reason(gap: &GameDbRepertoireGap, step: &Step, whose: &Whose) -> String {
    let games = text::games_count(text::Count::of(gap.games as f64));
    let decided = gap.won + gap.drawn + gap.lost;
    let mut parts = Vec::new();
    match whose {
        Whose::Yours => {
            parts.push(if gap.yours {
                text::practice::you_played_it_in(&games)
            } else {
                text::practice::played_against_you_in(&games)
            });
            let points = gap.won as f64 + gap.drawn as f64 / 2.;
            parts.extend(percent(points, decided).map(|score| text::practice::you_scored(&score)));
        }
        Whose::Player { name, .. } => {
            parts.push(text::practice::played_it_in(name, &games));
            let player_points = gap.lost as f64 + gap.drawn as f64 / 2.;
            parts.extend(
                percent(player_points, decided).map(|score| text::practice::scored(name, &score)),
            );
        }
    }
    if gap.yours {
        let prepared: Vec<&str> = step.moves.iter().map(|(_, san, _)| san.as_str()).collect();
        parts.push(text::practice::repertoire_2(prepared.join(", ")));
    } else if !gap.prepared {
        parts.push(text::practice::NO_ANSWER_IN_THE_REPERTOIRE.to_string());
    }
    parts.extend(gap.last.as_ref().map(text::practice::last));
    parts.join(" · ")
}

pub(crate) fn open(
    steps: Vec<Step>,
    target: Target,
    color: Color,
    whose: Whose,
    window: &mut Window,
    cx: &mut App,
) {
    let title: SharedString = match &whose {
        Whose::Yours => text::practice::CHECK_AGAINST_YOUR_GAMES.text(),
        Whose::Player { name, .. } => text::practice::check_against(name).into(),
    };
    let view = cx.new(|cx| YourGamesCheck::new(steps, target, color, whose, cx));
    widgets::open_dialog(window, cx, move |dialog, _, _| {
        dialog
            .title(title.clone())
            .w(DialogSize::Large)
            .child(view.clone())
    });
}

pub(crate) struct YourGamesCheck {
    list_scroll: widgets::NestedScroll,
    steps: Vec<Step>,
    target: Target,
    color: Color,
    whose: Whose,
    answer: Option<GameDbRepertoireGames>,
    loading: Loading,
}

impl YourGamesCheck {
    fn new(
        steps: Vec<Step>,
        target: Target,
        color: Color,
        whose: Whose,
        cx: &mut Context<Self>,
    ) -> Self {
        let sent = sent(&steps);
        type Answer =
            std::pin::Pin<Box<dyn Future<Output = Result<GameDbRepertoireGames, CoreError>>>>;
        let core = cx.global::<AppCore>();
        let request: Answer = match &whose {
            Whose::Yours => Box::pin(core.lookup(sent.map(|steps| calls::GameDbRepertoireGames {
                steps,
                color: Side(color),
            }))),
            Whose::Player { database, .. } => Box::pin(core.lookup(calls::build(|| {
                Ok(calls::GameDbRepertoirePlayer {
                    steps: sent?,
                    color: Side(color),
                    database: DatabaseId::new(database.clone())?,
                })
            }))),
        };
        let mut this = YourGamesCheck {
            list_scroll: widgets::NestedScroll::new(),
            steps,
            target,
            color,
            whose,
            answer: None,
            loading: Loading::default(),
        };
        this.loading.load(
            cx,
            "database",
            |this| &mut this.loading,
            request,
            |this, answer, _| this.answer = answer.ok(),
        );
        this
    }

    fn summary(&self, answer: &GameDbRepertoireGames) -> String {
        let side = |color: Color| {
            if color == Color::White {
                text::SIDE_WHITE
            } else {
                text::SIDE_BLACK
            }
        };
        match &self.whose {
            Whose::Yours => {
                let side = side(self.color);
                if answer.games == 0 {
                    return text::practice::none_of_your_games_as(side);
                }
                let left: u64 = answer.gaps.iter().map(|gap| gap.games).sum();
                [
                    text::practice::as_3(
                        text::games_count(text::Count::of(answer.games as f64)),
                        side,
                    ),
                    text::practice::in_the_repertoire(answer.reached),
                    text::practice::left_it(text::Count(left)),
                ]
                .join(" · ")
            }
            Whose::Player { name, .. } => {
                let side = side(!self.color);
                if answer.games == 0 {
                    return text::practice::none_of_s_games_as(name, side);
                }
                let unanswered = answer.gaps.iter().filter(|gap| !gap.prepared).count();
                [
                    text::practice::as_3(
                        text::games_count(text::Count::of(answer.games as f64)),
                        side,
                    ),
                    text::practice::in_the_repertoire(answer.reached),
                    text::practice::moves_without_an_answer(text::Count::from(unanswered)),
                ]
                .join(" · ")
            }
        }
    }
}

impl Render for YourGamesCheck {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let Some(answer) = &self.answer else {
            let waiting = match &self.whose {
                Whose::Yours => text::practice::GOING_THROUGH_YOUR_GAMES.text(),
                Whose::Player { name, .. } => text::practice::going_through_s_games(name).into(),
            };
            return pending(&self.loading, waiting, &palette);
        };
        let summary = self.summary(answer);
        let rows: Vec<AnyElement> = answer
            .gaps
            .iter()
            .enumerate()
            .filter_map(|(index, gap)| {
                let step = self.steps.get(gap.step as usize)?.clone();
                let uci = gap.uci.clone();
                let row = line_row(
                    ("repertoire-games-move", index),
                    &step,
                    &gap.san,
                    &reason(gap, &step, &self.whose),
                    &palette,
                )
                .on_click({
                    let (step, uci) = (step.clone(), uci.clone());
                    move |_, window, cx| open_line(&step, &uci, window, cx)
                })
                .test_support();
                let target = self.target.clone();
                let add = (!gap.prepared).then(|| {
                    add_button(("repertoire-games-add", index), &gap.san).on_click(
                        move |_, window, cx| add_to_repertoire(&target, &step, &uci, window, cx),
                    )
                });
                Some(with_add(row, add).into_any_element())
            })
            .collect();
        answered(
            ("repertoire-games-summary", "repertoire-games-moves"),
            summary,
            rows,
            &self.list_scroll,
            &palette,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::GameDbRepertoireGap;
    use super::Step;
    use super::Whose;
    use super::reason;

    fn step(moves: &[&str]) -> Step {
        Step {
            start: String::new(),
            fen: String::new(),
            ply: 2,
            line: Vec::new(),
            moves: moves
                .iter()
                .map(|san| (String::new(), san.to_string(), String::new()))
                .collect(),
        }
    }

    #[test]
    fn a_gap_says_whose_move_it_was_and_how_it_went() {
        let mut gap = GameDbRepertoireGap {
            san: "Nc3".into(),
            yours: true,
            games: 2,
            drawn: 1,
            lost: 1,
            last: Some("2024.01.06".into()),
            ..GameDbRepertoireGap::default()
        };
        assert_eq!(
            reason(&gap, &step(&["Nf3", "d4"]), &Whose::Yours),
            "You played it in 2 games · You scored 25% · Repertoire: Nf3, d4 · Last\u{a0}2024.01.06"
        );
        gap.yours = false;
        gap.last = None;
        (gap.won, gap.drawn, gap.lost) = (0, 0, 0);
        assert_eq!(
            reason(&gap, &step(&["Nf3"]), &Whose::Yours),
            "Played against you in 2 games · No answer in the repertoire"
        );
    }

    #[test]
    fn a_players_move_says_how_they_scored_and_whether_it_is_prepared() {
        let whose = Whose::Player {
            database: "db".into(),
            name: "Rival".into(),
        };
        let mut gap = GameDbRepertoireGap {
            san: "c5".into(),
            games: 4,
            won: 1,
            drawn: 1,
            lost: 2,
            ..GameDbRepertoireGap::default()
        };

        assert_eq!(
            reason(&gap, &step(&["Nf3"]), &whose),
            "Rival played it in 4 games · Rival scored 63% · No answer in the repertoire"
        );
        gap.prepared = true;
        assert_eq!(
            reason(&gap, &step(&["Nf3"]), &whose),
            "Rival played it in 4 games · Rival scored 63%"
        );
    }
}
