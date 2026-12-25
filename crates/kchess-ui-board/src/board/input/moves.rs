use super::*;

impl ChessBoard {
    pub(in crate::board) fn play_move(
        &mut self,
        from: Square,
        to: Square,
        premove: bool,
        slide: bool,
        cx: &mut Context<Self>,
    ) {
        let promotes = self.pieces.piece_at(from).is_some_and(|piece| {
            piece.role == Role::Pawn && matches!(to.rank(), Rank::First | Rank::Eighth)
        });
        if promotes {
            let mode = crate::settings::frontend(cx).promotion;
            let chosen = self
                .pre_promotion
                .iter()
                .position(|&(f, t, _)| premove && (f, t) == (from, to))
                .map(|index| self.pre_promotion.remove(index).2);
            let auto = !self.ctrl
                && (mode == PromotionMode::Queen || (premove && mode == PromotionMode::Premove));
            if let Some(role) = chosen.or(auto.then_some(Role::Queen)) {
                self.land(from, to, Some(role), slide, cx);
                cx.emit(BoardEvent::Move(format!("{from}{to}{}", role.char())));
            } else {
                self.land(from, to, None, slide, cx);
                self.promotion = Some((from, to));
                self.promotion_pre = false;
                self.promotion_choice = 0;
            }
        } else {
            self.land(from, to, None, slide, cx);
            cx.emit(BoardEvent::Move(format!("{from}{to}")));
        }
        cx.notify();
    }

    fn land(
        &mut self,
        from: Square,
        to: Square,
        promotion: Option<Role>,
        slide: bool,
        cx: &mut Context<Self>,
    ) {
        let mut next = self.pieces.clone();
        apply_move(&mut next, from, to, promotion);
        self.animation = None;
        if slide {
            self.animate(&next, self.state.orientation, cx);
        }
        self.pieces = next;
        self.moved(from, to);
        self.landed = Some((from, to));
    }

    pub(in crate::board) fn moved(&mut self, from: Square, to: Square) {
        self.state.last_move = Some((from, to));
        self.state.check = None;
        self.state.badge = None;
        self.state.movable = None;
        self.state.dests.clear();
        self.state.drops.clear();
    }

    pub(super) fn ask_pre_promotion(&mut self, cx: &mut Context<Self>) {
        let Some(&(from, to)) = self.queued.last() else {
            return;
        };
        self.pre_promotion.retain(|&(f, t, _)| (f, t) != (from, to));
        let before = self.queued.len() - 1;
        let mut board = self.pieces.clone();
        if self.queue_mode {
            for &(f, t) in &self.queued[..before] {
                let role = Self::promotes(&board, f, t).then_some(Role::Queen);
                apply_move(&mut board, f, t, role);
            }
        }
        if !Self::promotes(&board, from, to) {
            return;
        }
        let mode = crate::settings::frontend(cx).promotion;
        if !self.ctrl && mode != PromotionMode::Ask {
            self.pre_promotion.push((from, to, Role::Queen));
        } else {
            self.promotion = Some((from, to));
            self.promotion_pre = true;
            self.promotion_choice = 0;
        }
    }

    pub(in crate::board) fn promotions(&self) -> &'static [(Role, kchess_ui::text::Message)] {
        keyboard::promotions(self.state.premove_rules)
    }

    pub(in crate::board) fn promote(&mut self, role: Role, cx: &mut Context<Self>) {
        let Some((from, to)) = self.promotion.take() else {
            return;
        };
        if self.promotion_pre {
            self.pre_promotion.push((from, to, role));
        } else {
            if let Some(pawn) = self.pieces.piece_at(to) {
                self.pieces.set_piece_at(
                    to,
                    Piece {
                        color: pawn.color,
                        role,
                    },
                );
            }
            cx.emit(BoardEvent::Move(format!("{from}{to}{}", role.char())));
        }
        cx.notify();
    }

    pub(in crate::board) fn cancel_promotion(&mut self, cx: &mut Context<Self>) {
        if self.promotion.take().is_none() {
            return;
        }
        if self.promotion_pre {
            if self.queue_mode {
                self.queued.pop();
            } else {
                self.clear_queue();
            }
            cx.notify();
        } else {
            self.undo_move(cx);
        }
    }

    pub(in crate::board) fn targets(&self) -> Vec<Square> {
        if let Some(role) = self.selected_drop {
            return self.state.drops.get(&role).cloned().unwrap_or_default();
        }
        let Some(square) = self.selected else {
            return Vec::new();
        };
        if self.state.edit.is_some() {
            Vec::new()
        } else if self.state.movable.is_some() {
            self.state.dests.get(&square).cloned().unwrap_or_default()
        } else if self
            .planned()
            .piece_at(square)
            .is_some_and(|piece| Some(piece.color) == self.state.premove)
        {
            self.premove_targets(square)
        } else {
            Vec::new()
        }
    }
}
