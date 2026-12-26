use super::*;

impl ChessBoard {
    pub(crate) fn has_keys(&self, window: &Window) -> bool {
        self.focus
            .as_ref()
            .is_some_and(|focus| focus.is_focused(window))
    }

    pub(crate) fn focus_handle(&mut self, cx: &mut App) -> FocusHandle {
        self.focus
            // gpui-lints: allow(assign_in_render) made once, by the first draw that takes keys: a preview never makes one
            .get_or_insert_with(|| cx.focus_handle().tab_index(0).tab_stop(true))
            .clone()
    }

    pub(in crate::board) fn cursor(&self) -> Square {
        self.cursor
            .unwrap_or_else(|| keyboard::start(self.state.orientation, self.state.last_move))
    }

    pub(in crate::board) fn interactive(&self) -> bool {
        !self.state.preview
            && (self.state.edit.is_some()
                || self.state.movable.is_some()
                || self.state.premove.is_some())
    }

    pub(in crate::board) fn key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.has_keys(window) || event.keystroke.modifiers.modified() {
            return;
        }
        let key = event.keystroke.key.as_str();
        if key == "space" && crate::space_talks(cx) {
            return;
        }
        if self.keyboard(key, cx) {
            cx.stop_propagation();
        }
    }

    pub(super) fn keyboard(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if let Some((_, to)) = self.promotion {
            let white = to.rank() == Rank::Eighth;
            let picker_hangs_from_top = (self.state.orientation == Color::White) == white;
            let key = match key {
                "up" if !picker_hangs_from_top => "down",
                "down" if !picker_hangs_from_top => "up",
                key => key,
            };
            match keyboard::promotion_key(self.promotions(), self.promotion_choice, key) {
                Some(keyboard::PromotionKey::Highlight(choice)) => {
                    self.promotion_choice = choice;
                    cx.notify();
                }
                Some(keyboard::PromotionKey::Pick(role)) => self.promote(role, cx),
                Some(keyboard::PromotionKey::Cancel) => self.cancel_promotion(cx),
                None => return false,
            }
            return true;
        }
        if let Some(square) = keyboard::step(self.cursor(), self.state.orientation, key) {
            self.cursor = Some(square);
            cx.notify();
            return true;
        }
        match key {
            "enter" | "space" => self.activate(self.cursor(), cx),
            "escape" => self.let_go(cx),
            _ => false,
        }
    }

    pub(in crate::board) fn activate(&mut self, square: Square, cx: &mut Context<Self>) -> bool {
        if self.state.preview {
            return false;
        }
        if let Some(tool) = self.state.edit {
            self.edit_key(tool, square, cx);
            return true;
        }
        let busy =
            self.selected.is_some() || self.selected_drop.is_some() || !self.queued.is_empty();
        cx.emit(BoardEvent::Select(square));
        self.ctrl = false;
        self.queue_mode = crate::settings::frontend(cx).premove_queue;
        let press = self.press_key(square);
        match press {
            Press::Drop(role) => self.drop_piece(role, square, cx),
            Press::Play(from) => {
                self.dragged = false;
                self.play_move(from, square, false, true, cx);
            }
            Press::Queued if !self.queued.is_empty() => self.ask_pre_promotion(cx),
            Press::Pick { .. } | Press::Queued | Press::Clear => {}
        }
        cx.notify();
        busy || press != Press::Clear || self.interactive()
    }

    pub(in crate::board) fn press_key(&mut self, square: Square) -> Press {
        let press = self.decide(square);
        if let Press::Pick { again, .. } = press {
            if !self.queue_mode {
                self.clear_queue();
            }
            if again {
                self.selected = None;
            }
        }
        press
    }

    pub(super) fn let_go(&mut self, cx: &mut Context<Self>) -> bool {
        let busy = self.selected.take().is_some()
            | self.selected_drop.take().is_some()
            | self.clear_queue();
        if busy {
            cx.notify();
        }
        busy
    }
}
