use super::*;
use kchess_ui::text;

impl Steps for ComputerPage {
    fn steps(&self, _: &App) -> Option<(usize, usize)> {
        Some((self.ply(), self.game().moves().len()))
    }

    fn step_to(&mut self, ply: usize, _: &mut Window, cx: &mut Context<Self>) {
        self.show_ply(ply, cx);
    }

    fn wheel(&mut self) -> &mut view::Wheel {
        &mut self.wheel
    }
}

impl Resumes for ComputerPage {
    fn saver(&mut self) -> &mut SessionSaver<Self> {
        &mut self.saver
    }

    fn snapshot(&mut self, _: &mut Context<Self>) -> SessionDocument {
        SessionDocument::Computer(self.game().session(self.host().now))
    }

    fn resume(&mut self, saved: Option<Sessions>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(mut saved) = saved {
            if let Some(game) = saved.computer.take() {
                match ComputerGame::resume(Some(game), &self.host()) {
                    Ok(game) => {
                        self.end_sound = crate::sound::EndSound::opened(game.over());
                        self.session = new_session(game);
                    }
                    Err(cause) => {
                        self.log_warn(&text::computer::the_saved_game_could_not_be(&cause))
                    }
                }
            }
            let identity = saved.take_identity(HistoryKind::Computer);
            self.keep_history(identity, cx);
        }
        self.select_level(window, cx);
        self.after_change(cx);
        if self.in_progress() {
            self.engine_opening = EngineOpening::Wanted;
        }
        self.step(ComputerInput::Resumed, cx);
        self.open_engine_early(cx);
    }
}

impl ComputerPage {
    pub(crate) fn keep_history(&mut self, identity: Option<Identity>, cx: &mut Context<Self>) {
        let source = self.game().archive_snapshot();
        let has_play = !self.game().moves().is_empty();
        self.history = Some(HistoryPlace::new(
            HistoryKind::Computer,
            identity,
            true,
            source,
            has_play,
            cx,
        ));
    }

    fn played_game(&self, engine: &str) -> PlayedGame {
        let user = self.user_color();
        let (white, black) = computer::players(user, engine);
        let mut game = PlayedGame::new(
            self.game().setup().clone(),
            self.game().moves().to_vec(),
            self.orientation(),
            white,
            black,
        );
        game.ply = Some(self.ply());
        game.result = self.game().outcome();
        game.player = Some(user);
        game
    }

    pub(crate) fn game_export(&self) -> PlayedGame {
        self.played_game(&self.opponent_name())
    }

    #[doc(hidden)]
    pub fn opponent_name(&self) -> SharedString {
        self.game()
            .opponent()
            .name()
            .map_or_else(|| text::computer::STOCKFISH.text(), SharedString::from)
    }

    #[doc(hidden)]
    pub fn opponent(&self) -> Opponent {
        self.game().opponent()
    }

    #[doc(hidden)]
    pub fn out_of_their_games(&self) -> Option<bool> {
        self.session.out_of_their_games()
    }

    pub(crate) fn review_game(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let level =
            || text::computer::stockfish_3(text::said(&engine_levels::label(self.game().level())));
        let engine = match self.game().opponent() {
            Opponent::Player(sparring) => text::computer::as_text(level(), &sparring.player),
            Opponent::People(band) => human::name(band),
            Opponent::Engine => level(),
        };
        let game = self.played_game(&engine);
        kchess_ui_board::analysis::open(
            kchess_ui_board::analysis::Open::Played { game, review: true },
            window,
            cx,
        );
    }
}
