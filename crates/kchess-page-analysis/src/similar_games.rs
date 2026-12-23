use super::*;
use crate::opening_report::game_row;
use kchess_contracts::check::Fen;
use kchess_contracts::types::GameDbSimilarGame;
use kchess_domain::variant::Variant;
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

impl AnalysisPage {
    pub(super) fn open_similar_games(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let fen = self.node().fen.clone();
        let orientation = self.orientation;
        let games = cx.new(|cx| SimilarGames::new(fen, orientation, cx));
        widgets::open_dialog(window, cx, move |dialog, _, _| {
            dialog
                .title(text::analysis::SIMILAR_GAMES)
                .w(DialogSize::Large)
                .child(games.clone())
        });
    }
}

pub(super) struct SimilarGames {
    orientation: Color,
    games: Option<Vec<GameDbSimilarGame>>,
    loading: crate::loading::Loading,
}

impl SimilarGames {
    fn new(fen: String, orientation: Color, cx: &mut Context<Self>) -> Self {
        let mut this = SimilarGames {
            orientation,
            games: None,
            loading: crate::loading::Loading::default(),
        };
        let request = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::GameDbSimilar {
                fen: Fen::new(fen)?,
            })
        }));
        this.loading.load(
            cx,
            "analysis",
            |this| &mut this.loading,
            request,
            |this, answer, _| this.games = answer.ok(),
        );
        this
    }

    fn row(
        &self,
        index: usize,
        similar: &GameDbSimilarGame,
        palette: &Palette,
    ) -> impl IntoElement + use<> {
        let game = &similar.found.game;
        let percent = widgets::format_percent(f64::from(similar.percent));
        game_row(
            ("similar-game", index),
            &similar.found,
            similar.ply as usize,
            palette,
        )
        .test_support()
        .aria_label(text::analysis::alike_against(
            &percent,
            &game.white,
            &game.black,
        ))
        .tooltip(kchess_ui_board::board::preview_tip(
            similar.fen.clone(),
            String::new(),
            Variant::Standard,
            self.orientation,
        ))
        .child(
            div()
                .w(px(44.))
                .flex_none()
                .text_align_end()
                .text_size(font::SMALL)
                .child(percent),
        )
    }
}

impl Render for SimilarGames {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let Some(games) = &self.games else {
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
        if games.is_empty() {
            return v_flex().child(widgets::empty_state(
                icon("database"),
                text::analysis::NO_SIMILAR_GAMES,
                text::analysis::NO_GAME_IN_YOUR_DATABASES_COMES,
                &palette,
            ));
        }
        v_flex().gap(space::XXS).children(
            games
                .iter()
                .enumerate()
                .map(|(index, similar)| self.row(index, similar, &palette)),
        )
    }
}
