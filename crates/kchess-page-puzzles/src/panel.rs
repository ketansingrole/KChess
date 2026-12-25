use super::*;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

pub(crate) type NextPuzzle = Box<dyn Fn(&mut Window, &mut App)>;

fn clue(puzzle: &Puzzle) -> Option<AnyElement> {
    let clue = kchess_domain::coach::puzzle_clue(&puzzle.fen, &puzzle.solution)?;
    Some(
        div()
            .text_size(font::BODY)
            .child(text::said(&clue))
            .into_any_element(),
    )
}

pub(super) fn coach_allowed(rated: bool, status: PuzzleStatus) -> bool {
    !rated || status.is_over()
}

fn coach_block(
    board_entity: &Entity<PuzzleBoard>,
    puzzle: &Puzzle,
    status: PuzzleStatus,
    rated: bool,
    cx: &App,
    palette: &Palette,
) -> Option<AnyElement> {
    if !coach_allowed(rated, status) {
        return None;
    }
    let shown = board_entity.read(cx);
    let on_board = shown.puzzle()?;
    let solution = &puzzle.solution;
    let current = (
        on_board.fen().to_string(),
        solution.get(on_board.index()..)?.to_vec(),
    );
    let whole = (puzzle.fen.clone(), solution.clone());
    let merged =
        |(fen, moves): &(String, Vec<String>), kind, played: Option<&str>| AiRequestFields {
            kind,
            fen: fen.clone(),
            played: played.map(str::to_string),
            moves: moves.clone(),
            best: Vec::new(),
            refutation: Vec::new(),
            mate_before: None,
            mate_after: None,
        };
    let (id, label, request, on_answer): (_, _, _, Option<crate::ai::OnAnswer>) =
        if status.is_over() {
            (
                "puzzle-why",
                text::puzzles::EXPLAIN,
                merged(&whole, AiKind::Solution, None),
                None,
            )
        } else if let Some(wrong) = shown.last_wrong() {
            (
                "puzzle-wrong",
                text::puzzles::WHY_NOT,
                merged(&current, AiKind::Wrong, Some(wrong)),
                None,
            )
        } else {
            let board = board_entity.downgrade();
            let nudged: crate::ai::OnAnswer = std::rc::Rc::new(move |cx| {
                board.update(cx, |board, _| board.nudged()).ok();
            });
            (
                "puzzle-nudge",
                text::puzzles::NUDGE_NOT_COUNTED,
                merged(&current, AiKind::Nudge, None),
                Some(nudged),
            )
        };
    crate::ai::explain_block(
        id,
        label.as_str(),
        shown.explainer(),
        request,
        shown.orientation(),
        on_answer,
        cx,
        palette,
    )
}

pub(crate) fn status_panel(
    board_entity: &Entity<PuzzleBoard>,
    themes: &[Theme],
    next: Option<NextPuzzle>,
    rated: bool,
    cx: &App,
    palette: &Palette,
) -> AnyElement {
    let shown = board_entity.read(cx);
    let Some(board) = shown.puzzle() else {
        return div().into_any_element();
    };
    let puzzle = board.puzzle.clone();
    let player = board.player_color();
    let status = shown.status();
    let hinted = shown.hinted();
    let (tone, glyph, title) = status_look(shown, player);
    let playing = status == PuzzleStatus::Playing;
    let finished = status.is_over();
    let facts = finished.then(|| puzzle_facts(&puzzle, themes, palette));
    v_flex()
        .gap(space::M)
        .child(widgets::StatusBanner::new(tone, glyph, title.into()).announce())
        .children(hinted.then(|| clue(&puzzle)).flatten())
        .when(rated && playing && shown.hint_used(), |panel| {
            panel.child(widgets::caption(
                text::puzzles::UNRATED_A_HINT_WAS_USED,
                palette,
            ))
        })
        .children(coach_block(
            board_entity,
            &puzzle,
            status,
            rated,
            cx,
            palette,
        ))
        .child(widgets::panel_actions(
            !finished && next.is_some(),
            (if finished {
                finished_actions(&puzzle, shown.wrong_moves())
            } else {
                playing_actions(board_entity, hinted, rated)
            })
            .into_iter()
            .map(Into::into)
            .chain([widgets::fit(
                Button::new("puzzle-flip")
                    .ghost()
                    .icon(icon("arrow-up-down"))
                    .tooltip_with_action(text::FLIP_BOARD, &kchess_ui_board::FlipBoard, None)
                    .accessibility_label(text::FLIP_BOARD)
                    .on_click({
                        let board = board_entity.downgrade();
                        move |_, _, cx| {
                            board.update(cx, |board, cx| board.flip(cx)).ok();
                        }
                    }),
            )])
            .chain(next.map(|next| {
                widgets::trailing_icon(
                    Button::new("puzzle-next")
                        .w_full()
                        .when(finished, |button| button.primary())
                        .when(!finished, |button| button.outline()),
                    text::puzzles::NEXT,
                    "arrow-right",
                )
                .on_click(move |_, window, cx| next(window, cx))
                .into_any_element()
                .into()
            })),
        ))
        .children(facts)
        .into_any_element()
}

fn status_look(shown: &PuzzleBoard, player: Color) -> (Tone, Icon, String) {
    let (outcome, feedback, waiting) = (shown.outcome(), shown.feedback(), shown.waiting());
    let color = if player == Color::White {
        text::SIDE_WHITE
    } else {
        text::SIDE_BLACK
    };
    match shown.status() {
        PuzzleStatus::Revealed => (
            Tone::Loss,
            icon("eye"),
            text::puzzles::SOLUTION_SHOWN_NOT_COUNTED_AS_SOLVED.to_string(),
        ),
        PuzzleStatus::Solved if outcome == Some(true) => (
            Tone::Win,
            icon("trophy"),
            text::puzzles::PUZZLE_SOLVED.to_string(),
        ),
        PuzzleStatus::Solved => (
            Tone::Plain,
            icon("check"),
            if shown.was_nudged() {
                text::puzzles::SOLVED_WITH_A_NUDGE_NOT_COUNTED.to_string()
            } else {
                text::puzzles::SOLVED_AFTER_A_MISTAKE_NOT_COUNTED.to_string()
            },
        ),
        PuzzleStatus::Failed => (
            Tone::Loss,
            icon("x"),
            text::puzzles::NOT_THE_MOVE_PUZZLE_OVER.to_string(),
        ),
        _ if feedback == Feedback::Wrong => (
            Tone::Loss,
            icon("x"),
            text::puzzles::THATS_NOT_THE_MOVE_TRY_AGAIN.to_string(),
        ),
        _ if waiting => (
            Tone::Plain,
            icon("hourglass"),
            text::puzzles::GOOD_MOVE.to_string(),
        ),
        _ => (
            Tone::Plain,
            icon("mouse-pointer-click"),
            text::puzzles::find_the_best_move_for(color),
        ),
    }
}

fn puzzle_facts(puzzle: &Puzzle, themes: &[Theme], palette: &Palette) -> Div {
    v_flex()
        .gap(space::S)
        .text_size(font::BODY)
        .child(
            h_flex()
                .gap(space::S)
                .child(
                    div()
                        .w(px(64.))
                        .text_color(palette.text_muted)
                        .child(text::puzzles::RATING),
                )
                .child(format!("{}", puzzle.rating)),
        )
        .child(
            h_flex()
                .items_start()
                .gap(space::S)
                .child(
                    div()
                        .w(px(64.))
                        .text_color(palette.text_muted)
                        .child(text::puzzles::THEMES),
                )
                .child(
                    h_flex().flex_1().flex_wrap().gap(space::XS).children(
                        puzzle
                            .themes
                            .iter()
                            .map(String::as_str)
                            .enumerate()
                            .map(|(index, theme)| theme_pill(index, theme, themes, palette)),
                    ),
                ),
        )
}

fn theme_pill(
    index: usize,
    theme: &str,
    themes: &[Theme],
    palette: &Palette,
) -> impl IntoElement + use<> {
    let name = theme_name(theme, themes);
    let trainable = themes.iter().any(|known| known.key == theme);
    let key = theme.to_string();
    div()
        .id(("puzzle-theme", index))
        .test_support()
        .px(space::S_NUDGE)
        .py(space::HAIRLINE)
        .rounded(radii::BOX)
        .border_1()
        .border_color(palette.border_accented)
        .bg(palette.elevated)
        .text_size(font::SMALL)
        .when(trainable, |pill| {
            pill.role(gpui_kit::Role::Button)
                .aria_label(text::puzzles::train(&name))
                .cursor_pointer()
                .pressable(palette)
                .on_click(move |_, window, cx| train_theme(key.clone(), window, cx))
        })
        .child(name)
}

fn finished_actions(
    puzzle: &Puzzle,
    wrong: &[kchess_contracts::types::PuzzleWrongMove],
) -> Vec<AnyElement> {
    let (studied, wrong) = (puzzle.clone(), wrong.to_vec());
    vec![
        Button::new("puzzle-analyse")
            .w_full()
            .outline()
            .icon(icon("microscope"))
            .label(text::puzzles::ANALYSE)
            .tooltip(text::PAGE_ANALYSIS)
            .on_click(move |_, window, cx| {
                kchess_ui_board::analysis::open(
                    kchess_ui_board::analysis::Open::Puzzle {
                        puzzle: studied.clone(),
                        wrong_moves: wrong.clone(),
                    },
                    window,
                    cx,
                )
            })
            .into_any_element(),
    ]
}

fn playing_actions(
    board_entity: &Entity<PuzzleBoard>,
    hinted: bool,
    rated: bool,
) -> Vec<AnyElement> {
    vec![
        Button::new("puzzle-hint")
            .w_full()
            .when(hinted, |button| button.primary())
            .when(!hinted, |button| button.outline())
            .icon(icon("lightbulb"))
            .label(text::puzzles::HINT)
            .when(rated, |button| {
                button.tooltip(text::puzzles::MAKES_THIS_PUZZLE_UNRATED)
            })
            .on_click({
                let board = board_entity.downgrade();
                move |_, _, cx| {
                    board.update(cx, |board, cx| board.hint(cx)).ok();
                }
            })
            .into_any_element(),
        Button::new("puzzle-solution")
            .w_full()
            .outline()
            .icon(icon("eye"))
            .label(text::puzzles::SOLUTION)
            .on_click({
                let board = board_entity.downgrade();
                move |_, _, cx| {
                    board.update(cx, |board, cx| board.show_solution(cx)).ok();
                }
            })
            .into_any_element(),
    ]
}
