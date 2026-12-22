use super::*;
use gpui_kit::component::WindowExt as _;
use kchess_contracts::check::Fen;
use kchess_contracts::types::{
    GameDbFoundGame, GameDbOpeningLine, GameDbOpeningReport, LookupMove,
};
use kchess_domain::tree::pv_san;
use kchess_domain::variant::Variant;
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

fn results(white: u64, draws: u64, black: u64) -> LookupMove {
    let count = |n: u64| Some(i64::try_from(n).unwrap_or(i64::MAX));
    LookupMove {
        white: count(white),
        draws: count(draws),
        black: count(black),
        ..LookupMove::default()
    }
}

pub(super) fn line_text(fen: &str, line: &GameDbOpeningLine) -> String {
    let ucis: Vec<&str> = line.moves.iter().map(|m| m.uci.as_str()).collect();
    pv_san(fen, &ucis, ucis.len(), Variant::Standard)
        .into_iter()
        .map(|m| m.label)
        .collect::<Vec<_>>()
        .join(" ")
}

impl AnalysisPage {
    pub(super) fn open_opening_report(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let fen = self.node().fen.clone();
        let page = cx.entity().downgrade();
        let report = cx.new(|cx| OpeningReport::new(page, fen, cx));
        widgets::open_dialog(window, cx, move |dialog, _, _| {
            dialog
                .title(text::analysis::OPENING_REPORT)
                .w(DialogSize::Large)
                .child(report.clone())
        });
    }
}

pub(super) struct OpeningReport {
    page: WeakEntity<AnalysisPage>,
    fen: String,
    report: Option<GameDbOpeningReport>,
    loading: crate::loading::Loading,
}

impl OpeningReport {
    fn new(page: WeakEntity<AnalysisPage>, fen: String, cx: &mut Context<Self>) -> Self {
        let mut this = OpeningReport {
            page,
            fen: fen.clone(),
            report: None,
            loading: crate::loading::Loading::default(),
        };
        let request = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::GameDbOpeningReport {
                fen: Fen::new(fen)?,
            })
        }));
        this.loading.load(
            cx,
            "analysis",
            |this| &mut this.loading,
            request,
            |this, answer, _| this.report = answer.ok(),
        );
        this
    }

    fn play(&self, line: &GameDbOpeningLine, window: &mut Window, cx: &mut App) {
        let ucis: Vec<String> = line.moves.iter().map(|m| m.uci.clone()).collect();
        window.close_dialog(cx);
        self.page
            .update(cx, |page, cx| {
                page.play_line(&ucis, ucis.len().saturating_sub(1), cx)
            })
            .ok();
    }

    fn line_row(
        &self,
        index: usize,
        line: &GameDbOpeningLine,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> impl IntoElement + use<> {
        let text = line_text(&self.fen, line);
        let games = line.white + line.draws + line.black;
        let chosen = line.clone();
        h_flex()
            .id(("opening-line", index))
            .test_support()
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(text::analysis::play_3(&text))
            .gap(space::M)
            .px(space::S)
            .py(space::S_NUDGE)
            .rounded(radii::BOX)
            .text_size(font::BODY)
            .cursor_pointer()
            .pressable(palette)
            .on_click(cx.listener(move |this, _, window, cx| this.play(&chosen, window, cx)))
            .child(div().flex_1().min_w_0().child(text))
            .child(
                div()
                    .w(px(56.))
                    .flex_none()
                    .text_align_end()
                    .text_size(font::SMALL)
                    .text_color(palette.text_muted)
                    .child(widgets::format_count(games as f64)),
            )
            .child(
                div()
                    .w(px(140.))
                    .flex_none()
                    .flex()
                    .child(kchess_ui_explorer::result_bar(
                        &results(line.white, line.draws, line.black),
                        20,
                        palette,
                    )),
            )
    }

    fn game_row(
        index: usize,
        found: &GameDbFoundGame,
        palette: &Palette,
    ) -> impl IntoElement + use<> {
        let game = &found.game;
        let player = |name: &str, elo: Option<u32>| match elo {
            Some(elo) => format!("{name} {elo}"),
            None => name.to_string(),
        };
        let detail = [
            game.event.clone(),
            game.date
                .as_deref()
                .map(|date| date.chars().take(4).collect()),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<String>>()
        .join(" · ");
        let (database, row) = (found.database.clone(), game.clone());
        h_flex()
            .id(("opening-best", index))
            .test_support()
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(text::analysis::against(
                &game.white,
                &game.black,
                &game.result,
            ))
            .gap(space::M)
            .px(space::S)
            .py(space::S_NUDGE)
            .rounded(radii::BOX)
            .text_size(font::SMALL)
            .cursor_pointer()
            .pressable(palette)
            .on_click(move |_, window, cx| {
                window.close_dialog(cx);
                kchess_ui_board::analysis::open_database_game(
                    database.clone(),
                    row.id,
                    row.white.clone(),
                    row.black.clone(),
                    window,
                    cx,
                );
            })
            .child(div().flex_1().min_w_0().truncate().child(format!(
                "{} – {}",
                player(&game.white, game.white_elo),
                player(&game.black, game.black_elo)
            )))
            .child(div().flex_none().child(game.result.as_str()))
            .child(
                div()
                    .w(px(180.))
                    .flex_none()
                    .truncate()
                    .text_color(palette.text_muted)
                    .child(detail),
            )
    }
}

impl Render for OpeningReport {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let Some(report) = self.report.clone() else {
            let body = match self.loading.error() {
                Some(error) => div()
                    .text_color(palette.error)
                    .child(error.clone())
                    .into_any_element(),
                None => widgets::loading(text::analysis::READING_THE_DATABASES, &palette)
                    .into_any_element(),
            };
            return v_flex().child(body);
        };
        let games = report.white + report.draws + report.black;
        if games == 0 {
            return v_flex().child(widgets::empty_state(
                icon("database"),
                text::analysis::NO_GAMES_REACHED_THIS_POSITION,
                text::analysis::THE_REPORT_COUNTS_THE_GAMES_IN,
                &palette,
            ));
        }
        let summary = text::games_count(text::Count::of(games as f64));
        let lines: Vec<AnyElement> = report
            .lines
            .iter()
            .enumerate()
            .map(|(index, line)| self.line_row(index, line, cx, &palette).into_any_element())
            .collect();
        let best: Vec<AnyElement> = report
            .best
            .iter()
            .enumerate()
            .map(|(index, found)| Self::game_row(index, found, &palette).into_any_element())
            .collect();
        v_flex()
            .gap(space::L)
            .child(
                h_flex()
                    .gap(space::M)
                    .child(
                        div()
                            .id("opening-games")
                            .test_support()
                            .aria_label(summary.clone())
                            .text_size(font::BODY)
                            .text_color(palette.text_muted)
                            .child(summary),
                    )
                    .child(div().flex_1().flex().child(kchess_ui_explorer::result_bar(
                        &results(report.white, report.draws, report.black),
                        8,
                        &palette,
                    ))),
            )
            .child(
                v_flex()
                    .gap(space::XXS)
                    .child(widgets::heading(text::analysis::MAIN_LINES, &palette))
                    .children(lines),
            )
            .when(!best.is_empty(), |body| {
                body.child(
                    v_flex()
                        .gap(space::XXS)
                        .child(widgets::heading(text::analysis::STRONGEST_GAMES, &palette))
                        .children(best),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::line_text;
    use kchess_contracts::types::GameDbOpeningLine;
    use kchess_contracts::types::NoveltyMove;

    #[test]
    fn a_main_line_reads_with_its_move_numbers() {
        let line = |ucis: &[&str]| GameDbOpeningLine {
            moves: ucis
                .iter()
                .map(|uci| NoveltyMove {
                    san: String::new(),
                    uci: uci.to_string(),
                    games: 1,
                })
                .collect(),
            white: 1,
            draws: 0,
            black: 0,
        };
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        assert_eq!(
            line_text(start, &line(&["e2e4", "e7e5", "g1f3"])),
            "1. e4 e5 2. Nf3"
        );
        let black = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
        assert_eq!(line_text(black, &line(&["c7c5", "g1f3"])), "1… c5 2. Nf3");
    }
}
