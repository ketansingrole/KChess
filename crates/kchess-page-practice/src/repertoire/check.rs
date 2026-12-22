use kchess_ui::dialog_size::DialogSize;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use std::collections::HashMap;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::{MOST_STEPS, RepertoireSteps};
use kchess_contracts::types::{
    GameDbRepertoireCheck, GameDbRepertoireMove, GameDbVerdict, RepertoireStep, StudyChapter,
};
use kchess_domain::training::repertoire_check::{Counts, ENOUGH};
use kchess_ui::direction::h_flex;
use kchess_ui::icon;
use kchess_ui_board::analysis::{self, Open};
use shakmaty::Color;

use crate::core::AppCore;
use crate::game::STANDARD_FEN;
use crate::game::tree::TreeNode;
use crate::loading::Loading;
use crate::theme::{Palette, radii};
use crate::widgets::{self, KeyboardFocus as _, Pressable as _};
use kchess_domain::tree::numbered_line;

type Line = Vec<(u32, String, String)>;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Step {
    pub start: String,
    pub fen: String,
    pub ply: u32,
    pub line: Line,
    pub moves: Vec<(String, String, String)>,
}

pub(crate) fn steps(roots: &[TreeNode], color: Color) -> Vec<Step> {
    collect(roots, |node| super::to_play(node, color))
}

pub(crate) fn every_step(roots: &[TreeNode]) -> Vec<Step> {
    collect(roots, |node| !node.children.is_empty())
}

fn collect(roots: &[TreeNode], keep: impl Fn(&TreeNode) -> bool) -> Vec<Step> {
    let mut steps: Vec<Step> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for root in roots {
        let mut stack: Vec<(&TreeNode, Line)> = vec![(root, Vec::new())];
        while let Some((node, line)) = stack.pop() {
            if keep(node) {
                let moves = node
                    .children
                    .iter()
                    .map(|child| (child.uci.clone(), child.san.clone(), child.fen.clone()));
                match at.get(&node.fen) {
                    Some(&index) => {
                        let step = &mut steps[index];
                        for played in moves {
                            if !step.moves.iter().any(|(uci, ..)| *uci == played.0) {
                                step.moves.push(played);
                            }
                        }
                    }
                    None if steps.len() < MOST_STEPS => {
                        at.insert(node.fen.clone(), steps.len());
                        steps.push(Step {
                            start: root.fen.clone(),
                            fen: node.fen.clone(),
                            ply: node.ply,
                            line: line.clone(),
                            moves: moves.collect(),
                        });
                    }
                    None => {}
                }
            }
            for child in node.children.iter().rev() {
                let mut next = line.clone();
                next.push((node.ply, child.san.clone(), child.uci.clone()));
                stack.push((child, next));
            }
        }
    }
    steps
}

fn counts(played: &GameDbRepertoireMove) -> Counts {
    Counts {
        games: played.games,
        white: played.white,
        draws: played.draws,
        black: played.black,
    }
}

fn percent(part: u64, whole: u64) -> u64 {
    if whole == 0 {
        0
    } else {
        ((part as f64) * 100. / whole as f64).round() as u64
    }
}

pub(crate) fn reason(
    check: &GameDbRepertoireCheck,
    played: &GameDbRepertoireMove,
) -> Option<String> {
    let white = kchess_domain::rules::fen_turn(&check.fen) == Color::White;
    let games = |count: u64| text::games_count(text::Count::of(count as f64));
    let main = check.moves.iter().find(|other| other.verdict.is_none());
    let most_played = || {
        main.map(|main| text::practice::most_played(&main.san, percent(main.games, check.games)))
            .unwrap_or_default()
    };
    let score = |played: &GameDbRepertoireMove| {
        counts(played)
            .score(white)
            .map(|score| (score * 100.).round() as u64)
            .unwrap_or_default()
    };
    match played.verdict? {
        GameDbVerdict::Played => None,
        GameDbVerdict::Unplayed => Some(text::practice::no_game_played_it_of(
            games(check.games),
            most_played(),
        )),
        GameDbVerdict::Rare => Some(text::practice::of(
            percent(played.games, check.games),
            games(check.games),
            most_played(),
        )),
        GameDbVerdict::Weaker => {
            let main = main?;
            Some(text::practice::scores_in_scores_in(
                score(played),
                games(played.games),
                &main.san,
                score(main),
                games(main.games),
            ))
        }
    }
}

pub(crate) fn open(steps: Vec<Step>, target: Target, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| RepertoireCheck::new(steps, target, cx));
    widgets::open_dialog(window, cx, move |dialog, _, _| {
        dialog
            .title(text::practice::CHECK_AGAINST_DATABASES.text())
            .w(DialogSize::Large)
            .child(view.clone())
    });
}

pub(crate) struct RepertoireCheck {
    list_scroll: widgets::NestedScroll,
    steps: Vec<Step>,
    target: Target,
    checks: Option<Vec<GameDbRepertoireCheck>>,
    loading: Loading,
}

struct Listed {
    step: usize,
    uci: String,
    san: String,
    reason: String,
    instead: Option<(String, String)>,
}

impl RepertoireCheck {
    fn new(steps: Vec<Step>, target: Target, cx: &mut Context<Self>) -> Self {
        let sent = sent(&steps);
        let mut this = RepertoireCheck {
            list_scroll: widgets::NestedScroll::new(),
            steps,
            target,
            checks: None,
            loading: Loading::default(),
        };
        let request = cx
            .global::<AppCore>()
            .lookup(sent.map(|steps| calls::GameDbRepertoire { steps }));
        this.loading.load(
            cx,
            "database",
            |this| &mut this.loading,
            request,
            |this, answer, _| this.checks = answer.ok(),
        );
        this
    }

    fn listed(&self, checks: &[GameDbRepertoireCheck]) -> Vec<Listed> {
        checks
            .iter()
            .enumerate()
            .flat_map(|(step, check)| {
                let instead = check
                    .moves
                    .iter()
                    .find(|other| other.verdict.is_none())
                    .map(|other| (other.uci.clone(), other.san.clone()));
                check.moves.iter().filter_map(move |played| {
                    Some(Listed {
                        step,
                        uci: played.uci.clone(),
                        san: played.san.clone(),
                        reason: reason(check, played)?,
                        instead: instead.clone(),
                    })
                })
            })
            .collect()
    }

    fn row(
        &self,
        index: usize,
        listed: &Listed,
        cx: &Context<Self>,
        palette: &Palette,
    ) -> impl IntoElement + use<> {
        let step = self.steps[listed.step].clone();
        let uci = listed.uci.clone();
        let row = line_row(
            ("repertoire-check-move", index),
            &step,
            &listed.san,
            &listed.reason,
            palette,
        )
        .on_click({
            let step = step.clone();
            cx.listener(move |_, _, window, cx| open_line(&step, &uci, window, cx))
        })
        .test_support();
        let add_most_played = listed.instead.clone().map(|(uci, san)| {
            let target = self.target.clone();
            add_button(("repertoire-check-add", index), &san)
                .on_click(move |_, window, cx| add_to_repertoire(&target, &step, &uci, window, cx))
        });
        with_add(row, add_most_played)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Target {
    pub study: String,
    pub chapters: Vec<StudyChapter>,
}

impl Target {
    pub(crate) fn chapter_for(&self, start: &str, moves: &[String]) -> Option<String> {
        let mut best: Option<(usize, &str)> = None;
        for chapter in &self.chapters {
            let Some(tree) = TreeNode::from_pgn(&chapter.pgn) else {
                continue;
            };
            if tree.fen != start {
                continue;
            }
            let (mut node, mut depth) = (&tree, 0);
            for uci in moves {
                match node.children.iter().find(|child| child.uci == *uci) {
                    Some(child) => (node, depth) = (child, depth + 1),
                    None => break,
                }
            }
            if best.is_none_or(|(furthest, _)| depth > furthest) {
                best = Some((depth, &chapter.id));
            }
        }
        best.map(|(_, id)| id.to_string())
    }
}

pub(crate) fn add_to_repertoire(
    target: &Target,
    step: &Step,
    uci: &str,
    window: &mut Window,
    cx: &mut App,
) {
    let mut moves: Vec<String> = step.line.iter().map(|(.., uci)| uci.clone()).collect();
    moves.push(uci.to_string());
    let Some(chapter) = target.chapter_for(&step.start, &moves) else {
        return;
    };
    window.close_dialog(cx);
    analysis::open(
        Open::StudyLine {
            study: target.study.clone(),
            chapter,
            moves,
        },
        window,
        cx,
    );
}

pub(crate) fn add_button(id: (&'static str, usize), san: &str) -> Button {
    let label = text::practice::add_to_the_repertoire(san);
    Button::new(id)
        .ghost()
        .small()
        .size(kchess_ui::widgets::ICON_TARGET)
        .icon(icon("book-plus"))
        .tooltip(label.clone())
        .accessibility_label(label)
}

pub(crate) fn sent(steps: &[Step]) -> Result<RepertoireSteps, kchess_contracts::CoreError> {
    RepertoireSteps::new(
        steps
            .iter()
            .map(|step| RepertoireStep {
                fen: step.fen.clone(),
                moves: step.moves.iter().map(|(uci, ..)| uci.clone()).collect(),
            })
            .collect(),
    )
}

pub(crate) fn with_add(row: impl IntoElement + Styled, add: Option<Button>) -> Div {
    h_flex()
        .gap(space::XS)
        .child(row.flex_1().min_w_0())
        .children(add)
}

pub(crate) fn pending(loading: &Loading, waiting: SharedString, palette: &Palette) -> Div {
    let body = match loading.error() {
        Some(error) => div()
            .text_color(palette.error)
            .child(error.clone())
            .into_any_element(),
        None => widgets::loading(waiting, palette).into_any_element(),
    };
    v_flex().gap(space::M).child(body)
}

pub(crate) fn answered(
    (summary_id, moves_id): (&'static str, &'static str),
    summary: String,
    rows: Vec<AnyElement>,
    scroll: &widgets::NestedScroll,
    palette: &Palette,
) -> Div {
    v_flex()
        .gap(space::M)
        .child(
            h_flex().child(
                div()
                    .id(summary_id)
                    .test_support()
                    .aria_label(summary.clone())
                    .text_size(font::BODY)
                    .text_color(palette.text_muted)
                    .child(summary),
            ),
        )
        .child(
            widgets::nested_scroll(v_flex().id(moves_id).max_h(px(440.)), scroll)
                .gap(space::XXS)
                .children(rows),
        )
}

pub(crate) fn open_line(step: &Step, uci: &str, window: &mut Window, cx: &mut App) {
    let open = if step.start == STANDARD_FEN {
        let mut moves: Vec<String> = step.line.iter().map(|(.., uci)| uci.clone()).collect();
        moves.push(uci.to_string());
        Open::Line(moves)
    } else {
        Open::Position(after(&step.fen, uci).or_else(|| Some(step.fen.clone())))
    };
    window.close_dialog(cx);
    analysis::open(open, window, cx);
}

fn after(fen: &str, uci: &str) -> Option<String> {
    use kchess_domain::rules;
    let mut pos = rules::standard_from_fen(fen)?;
    let m = rules::legal_move(&pos, rules::parse_uci(uci)?)?;
    shakmaty::Position::play_unchecked(&mut pos, m);
    Some(rules::make_fen(&pos))
}

pub(crate) fn line_row(
    id: (&'static str, usize),
    step: &Step,
    san: &str,
    reason: &str,
    palette: &Palette,
) -> Stateful<Div> {
    let before: Vec<(u32, &str)> = step
        .line
        .iter()
        .map(|(ply, san, _)| (*ply, san.as_str()))
        .collect();
    let whole: Vec<(u32, &str)> = before.iter().copied().chain([(step.ply, san)]).collect();
    let line = numbered_line(whole.iter().copied());
    let lead = numbered_line(before.iter().copied());
    let played = line
        .strip_prefix(lead.as_str())
        .unwrap_or(line.as_str())
        .trim_start()
        .to_string();
    v_flex()
        .id(id)
        .role(Role::Button)
        .keyboard_focus(palette.primary)
        .aria_label(format!("{line}: {reason}"))
        .gap(space::XXS)
        .px(space::S)
        .py(space::S_NUDGE)
        .rounded(radii::BOX)
        .cursor_pointer()
        .pressable(palette)
        .child(
            h_flex()
                .gap(space::XS)
                .text_size(font::BODY)
                .when(!lead.is_empty(), |row| row.child(lead))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(played)),
        )
        .child(widgets::caption(reason.to_string(), palette))
}

impl Render for RepertoireCheck {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let Some(checks) = &self.checks else {
            return pending(
                &self.loading,
                text::practice::CHECKING_YOUR_MOVES.text(),
                &palette,
            );
        };
        let moves: usize = self.steps.iter().map(|step| step.moves.len()).sum();
        let unjudged: usize = checks
            .iter()
            .zip(&self.steps)
            .filter(|(check, _)| check.games < ENOUGH)
            .map(|(_, step)| step.moves.len())
            .sum();
        let listed = self.listed(checks);
        let summary = [
            Some(text::practice::moves_checked(text::Count::from(moves))),
            Some(text::practice::to_look_at(text::Count::from(listed.len()))),
            (unjudged > 0).then(|| {
                text::practice::with_too_few_games_to_judge(text::practice::moves_count(
                    text::Count::of(unjudged as f64),
                ))
            }),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<String>>()
        .join(" · ");
        let rows: Vec<AnyElement> = listed
            .iter()
            .enumerate()
            .map(|(index, listed)| self.row(index, listed, cx, &palette).into_any_element())
            .collect();
        answered(
            ("repertoire-check-summary", "repertoire-check-moves"),
            summary,
            rows,
            &self.list_scroll,
            &palette,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::every_step;
    use super::{Target, TreeNode, numbered_line, steps};
    use crate::repertoire::study_roots;
    use kchess_contracts::types::StudyChapter;
    use shakmaty::Color;

    fn root(pgn: &str) -> TreeNode {
        let chapter = StudyChapter {
            id: pgn.into(),
            name: pgn.into(),
            pgn: pgn.into(),
        };
        study_roots(&[chapter]).remove(0)
    }

    #[test]
    fn steps_are_the_positions_the_repertoire_answers_once_each() {
        let root = root("1. e4 (1. d4 d5 2. c4) e5 (1... c5 2. Nf3) 2. Nf3 (2. Nc3) *");
        let steps = steps(std::slice::from_ref(&root), Color::White);
        let read: Vec<(String, Vec<String>)> = steps
            .iter()
            .map(|step| {
                (
                    numbered_line(step.line.iter().map(|(ply, san, _)| (*ply, san.as_str()))),
                    step.moves.iter().map(|(_, san, _)| san.clone()).collect(),
                )
            })
            .collect();
        assert_eq!(
            read,
            [
                (String::new(), vec!["e4".to_string(), "d4".to_string()]),
                (
                    "1. e4 e5".to_string(),
                    vec!["Nf3".to_string(), "Nc3".to_string()]
                ),
                ("1. e4 c5".to_string(), vec!["Nf3".to_string()]),
                ("1. d4 d5".to_string(), vec!["c4".to_string()]),
            ]
        );
        let black = steps_for_black(&root);
        assert_eq!(black, ["1. e4", "1. d4"]);
    }

    #[test]
    fn a_move_joins_the_chapter_that_has_the_most_of_its_line() {
        let chapter = |id: &str, pgn: &str| StudyChapter {
            id: id.into(),
            name: id.into(),
            pgn: pgn.into(),
        };
        let target = Target {
            study: "study".into(),
            chapters: vec![
                chapter("open", "1. e4 e5 2. Nf3 *"),
                chapter("sicilian", "1. e4 c5 2. Nf3 d6 *"),
                chapter(
                    "french",
                    "[FEN \"rnbqkbnr/pppp1ppp/4p3/8/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2\"]\n\n2. d4 *",
                ),
            ],
        };
        let start = crate::game::STANDARD_FEN.to_string();
        let line = |moves: &str| -> Vec<String> { moves.split(' ').map(str::to_string).collect() };
        assert_eq!(
            target
                .chapter_for(&start, &line("e2e4 c7c5 b1c3"))
                .as_deref(),
            Some("sicilian")
        );
        assert_eq!(
            target.chapter_for(&start, &line("e2e4 c7c6")).as_deref(),
            Some("open")
        );
        assert_eq!(
            target
                .chapter_for(
                    "rnbqkbnr/pppp1ppp/4p3/8/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2",
                    &line("d2d4 d7d5")
                )
                .as_deref(),
            Some("french")
        );
        assert_eq!(target.chapter_for("8/8/8/8/8/8/8/8 w - - 0 1", &[]), None);
    }

    fn steps_for_black(root: &TreeNode) -> Vec<String> {
        steps(std::slice::from_ref(root), Color::Black)
            .iter()
            .map(|step| numbered_line(step.line.iter().map(|(ply, san, _)| (*ply, san.as_str()))))
            .collect()
    }

    #[test]
    fn a_line_reads_numbered() {
        assert_eq!(
            numbered_line([(0, "e4"), (1, "c5"), (2, "Nf3")]),
            "1. e4 c5 2. Nf3"
        );
        assert_eq!(numbered_line([(1, "c5"), (2, "Nf3")]), "1… c5 2. Nf3");
    }

    #[test]
    fn every_step_is_each_position_the_repertoire_goes_on_from_either_side() {
        let root = root("1. e4 e5 (1... c5 2. Nf3) 2. Nf3 *");
        let read: Vec<(String, Vec<String>)> = every_step(std::slice::from_ref(&root))
            .iter()
            .map(|step| {
                (
                    numbered_line(step.line.iter().map(|(ply, san, _)| (*ply, san.as_str()))),
                    step.moves.iter().map(|(_, san, _)| san.clone()).collect(),
                )
            })
            .collect();
        assert_eq!(
            read,
            [
                (String::new(), vec!["e4".to_string()]),
                (
                    "1. e4".to_string(),
                    vec!["e5".to_string(), "c5".to_string()]
                ),
                ("1. e4 e5".to_string(), vec!["Nf3".to_string()]),
                ("1. e4 c5".to_string(), vec!["Nf3".to_string()]),
            ]
        );
    }
}
