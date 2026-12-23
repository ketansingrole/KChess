use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::*;
use kchess_contracts::types::{AnalysisRequestFields, AnalysisUpdate};
use kchess_ui::text;

use crate::BooksPage;
use crate::position_engine::PositionEngine;
use crate::prefs::ViewPreference;
use crate::theme::Palette;

pub(crate) const LINES: u32 = 3;

pub(crate) fn engine_of(page: &mut BooksPage) -> &mut PositionEngine {
    &mut page.engine
}

fn assistance(cx: &App) -> bool {
    kchess_ui_board::live_game::handle(cx)
        .read(cx)
        .assistance_allowed()
}

impl BooksPage {
    pub(crate) fn engine_on(&self, cx: &App) -> bool {
        crate::prefs::get(cx).book_engine.unwrap_or(false)
    }

    fn toggle_engine(&mut self, cx: &mut Context<Self>) {
        let on = self.engine_on(cx);
        crate::prefs::set(cx, ViewPreference::BookEngine(Some(!on)));
        self.engine_changed(cx);
    }

    pub(crate) fn engine_active(&self, cx: &App) -> bool {
        self.shown
            && self.engine_ready
            && self.study.is_some()
            && self.engine_on(cx)
            && assistance(cx)
    }

    pub(crate) fn engine_changed(&mut self, cx: &mut Context<Self>) {
        let request = self
            .study
            .as_ref()
            .filter(|_| self.engine_active(cx) && self.ended().is_none())
            .map(|study| AnalysisRequestFields {
                fen: kchess_domain::rules::make_fen(study.position()),
                lines: LINES,
                infinite: Some(false),
                root_fen: Some(study.start_fen()),
                moves: Some(study.moves.iter().map(|(uci, _, _)| uci.clone()).collect()),
                client_id: None,
                variant: None,
                lichess_engine: None,
                beside: None,
            });
        self.engine.search(request, engine_of, cx);
        self.redraw_board(cx);
        cx.notify();
    }

    pub(crate) fn engine_update(&mut self, update: &AnalysisUpdate, cx: &mut Context<Self>) {
        if self.engine.receive(update) {
            self.redraw_board(cx);
            cx.notify();
        }
    }

    pub(crate) fn engine_status(
        &self,
        on: bool,
        ended: Option<&'static str>,
        cx: &Context<Self>,
    ) -> SharedString {
        if !assistance(cx) {
            text::books::PAUSED_DURING_YOUR_GAME.into()
        } else if !self.engine_ready {
            text::books::ENGINE_UNAVAILABLE.into()
        } else if let Some(error) = &self.engine.error {
            text::said(error).into()
        } else if !on {
            text::books::OFF.into()
        } else if self.study.is_none() {
            text::books::SET_UP_A_DIAGRAM.into()
        } else if let Some(ended) = ended {
            ended.into()
        } else {
            match &self.engine.update {
                None => text::books::STARTING.into(),
                Some(update) => text::books::depth(&update.depth).into(),
            }
        }
    }

    pub(crate) fn render_engine_head(
        &self,
        active: bool,
        ended: Option<&'static str>,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> AnyElement {
        let allowed = self.engine_ready && assistance(cx);
        let on = self.engine_on(cx);
        let status = self.engine_status(on, ended, cx);
        let score = if active && ended.is_none() {
            crate::game::tree::format_eval(self.engine.best())
        } else {
            "—".into()
        };
        crate::engine_view::engine_head(
            crate::engine_view::EngineHead {
                switch: Switch::new("books-engine")
                    .large()
                    .checked(on && allowed)
                    .disabled(!allowed)
                    .accessibility_label(text::books::ENGINE_ANALYSIS)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_engine(cx)))
                    .into_any_element(),
                score: score.into(),
                live: active,
                busy: active && ended.is_none() && self.engine.update.is_none(),
                status,
                failed: self.engine.error.is_some(),
                after_status: None,
                actions: None,
            },
            palette,
        )
        .into_any_element()
    }
}
