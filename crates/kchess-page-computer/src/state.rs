use super::*;

impl ComputerPage {
    pub(crate) fn play(&mut self, uci: &str, cx: &mut Context<Self>) {
        if !self.saver.loaded() {
            return self.put_back_refused_move(cx);
        }
        let plies = self.game().moves().len();
        self.step(ComputerInput::Move(uci.to_string()), cx);
        if self.game().moves().len() == plies {
            self.put_back_refused_move(cx);
        }
        self.changed(cx);
    }

    fn put_back_refused_move(&mut self, cx: &mut Context<Self>) {
        self.after_change(cx);
        self.board.update(cx, |board, cx| board.undo_move(cx));
    }

    pub(crate) fn typed_move(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.interactive() {
            return;
        }
        let position = self.position_at(self.ply());
        if let Some(uci) = self.moves.take(position.as_ref(), window, cx) {
            self.play(&uci, cx);
        }
    }

    pub(crate) fn moves(&self) -> &[String] {
        self.game().moves()
    }

    pub(crate) fn ply(&self) -> usize {
        self.game().ply()
    }

    fn warn_low_time(&mut self, cx: &mut Context<Self>) {
        let host = self.host();
        if self.game().over() {
            return;
        }
        let color = self.user_color();
        let initial = self.game().clock().map_or(0., |clock| clock.minutes) * 60.;
        let remaining = self.game().remaining(color, host.now);
        self.low_time.warn(color, remaining, initial, cx);
    }

    pub(crate) fn user_color(&self) -> Color {
        self.game().color()
    }

    pub(crate) fn orientation(&self) -> Color {
        if self.flipped {
            !self.user_color()
        } else {
            self.user_color()
        }
    }

    #[doc(hidden)]
    pub fn setup_variant(&self) -> Variant {
        self.game().setup().variant
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn setup_fen(&self) -> String {
        self.game().setup().fen.clone()
    }

    pub(crate) fn thinking(&self) -> bool {
        self.game().thinking()
    }

    pub(crate) fn position_at(&self, ply: usize) -> Option<shakmaty::variant::VariantPosition> {
        view::board_position_at(self.game().board(), ply)
    }

    pub(crate) fn sans(&self) -> Vec<String> {
        self.game().board().sans().to_vec()
    }

    pub(crate) fn interactive(&self) -> bool {
        self.saver.loaded()
            && self.engine == Engine::Ready
            && self.allowed
            && !self.game().over()
            && self.ply() == self.moves().len()
            && self
                .position_at(self.ply())
                .is_some_and(|position| shakmaty::Position::turn(&position) == self.user_color())
    }

    pub(crate) fn can_takeback(&self) -> bool {
        let moves = self.moves().len();
        let user_to_move = self
            .position_at(moves)
            .is_some_and(|position| shakmaty::Position::turn(&position) == self.user_color());
        !self.game().flagged() && (moves >= 2 || (moves == 1 && !user_to_move))
    }

    pub(crate) fn in_progress(&self) -> bool {
        !self.moves().is_empty() && self.game().result().is_none()
    }

    pub(crate) fn changed(&mut self, cx: &mut Context<Self>) {
        let player = self.user_color();
        self.end_sound
            .changed(self.game().outcome(), Some(player), cx);
        self.after_change(cx);
        SessionSaver::changed(self, cx);
        let has_play = !self.moves().is_empty();
        let source = self.game().archive_snapshot();
        if let Some(history) = &mut self.history {
            history.save(false, source, has_play, cx);
        }
    }

    pub(crate) fn reset_archive(&mut self, cx: &mut Context<Self>) {
        self.saver.open();
        if self.history.is_none() {
            return self.keep_history(None, cx);
        }
        let has_play = !self.moves().is_empty();
        let source = self.game().archive_snapshot();
        if let Some(history) = &mut self.history {
            history.reset(source, has_play, cx);
        }
    }

    pub(crate) fn after_change(&mut self, cx: &mut Context<Self>) {
        let interactive = self.interactive();
        let live = self.game().result().is_none();
        let mut state = view::board_state(
            self.game().setup(),
            self.moves(),
            self.ply(),
            self.orientation(),
            interactive.then_some(self.user_color()),
        );
        state.yours = Some(self.user_color());
        let premove = (live && self.ply() == self.moves().len()).then_some(self.user_color());
        surface::board_options(&mut state, live, premove, cx);
        self.board
            .update(cx, |board, cx| board.set_state(state, cx));
        self.sync_voice(cx);
        let running = self.game().timed() && !self.game().over();
        if running && self.ticker.is_none() {
            self.ticker = Some(crate::timer::every(crate::timer::TICK, cx, |this, cx| {
                let acted = this.step(ComputerInput::Tick, cx);
                this.warn_low_time(cx);
                let shown = [Color::White, Color::Black].map(|color| this.clock_text(color));
                if this.faces.changed(shown) || acted {
                    cx.notify();
                }
                if this.game().over() {
                    this.ticker = None;
                    this.changed(cx);
                    return false;
                }
                true
            }));
        } else if !running {
            self.ticker = None;
        }
        cx.notify();
    }

    pub(crate) fn show_ply(&mut self, ply: usize, cx: &mut Context<Self>) {
        self.step(ComputerInput::ShowPly(ply), cx);
        self.changed(cx);
    }
}
