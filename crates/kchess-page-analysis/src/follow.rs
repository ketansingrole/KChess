use super::engine::prefs_lines;
use super::panel_window::Fields;
use super::{AnalysisPage, LinesChoice};
use crate::board::{BoardEvent, ChessBoard};
use crate::core::{AppCore, ClientEvent, CoreEvent};
use crate::game_db::GameDbHandle;
use crate::prefs::ViewPreference;
use crate::quit::BoxedSave;
use crate::reviews::ReviewHandle;
use crate::settings::{SettingsChanged, SettingsHandle};
use crate::studies::StudyHandle;
use gpui_kit::component::input::InputEvent;
use gpui_kit::component::select::SelectEvent;
use gpui_kit::*;
use kchess_ui::text;
use kchess_ui_explorer::ExplorerEvent;

impl AnalysisPage {
    pub(super) fn persist_on_quit(cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        crate::quit::on_quit(cx, move |cx| {
            let page = weak.upgrade()?;
            let study = page.update(cx, |page, cx| page.persist_study(cx))?;
            Some(
                Box::pin(async move { study.await.map(|_| ()).map_err(|cause| cause.message) })
                    as BoxedSave,
            )
        });
    }

    pub(super) fn subscribe_fields(
        fields: &Fields,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        vec![
            cx.observe(&fields.explorer, |_, _, cx| cx.notify()),
            cx.subscribe(&fields.explorer, |this, _, event: &ExplorerEvent, cx| {
                let ExplorerEvent::Play(uci) = event;
                this.play(uci, cx);
            }),
            cx.subscribe(
                &fields.notes,
                |this, _, event: &InputEvent, cx| match event {
                    InputEvent::Change => this.write_comment(cx),
                    InputEvent::Focus => this.notes.editing = true,
                    InputEvent::Blur => {
                        this.notes.editing = false;
                        cx.notify();
                    }
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &fields.lines,
                window,
                |this, state, _: &SelectEvent<Vec<SharedString>>, window, cx| {
                    this.lines_chosen(state, window, cx)
                },
            ),
        ]
    }

    pub(super) fn subscribe(
        board: &Entity<ChessBoard>,
        typed: Subscription,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        let mut subscriptions = vec![
            cx.subscribe(board, |this, _, event: &BoardEvent, cx| match event {
                BoardEvent::Move(uci) => {
                    this.play(uci, cx);
                }
                BoardEvent::Drew(drawn) => this.save_drawn(drawn, cx),
                _ => {}
            }),
            cx.subscribe(
                &crate::voice::handle(cx),
                |this, _, event: &crate::voice::VoiceEvent, cx| this.voice_heard(event, cx),
            ),
            cx.observe(&crate::voice::handle(cx), |_, _, cx| cx.notify()),
            typed,
        ];
        subscriptions.extend(Self::follow_app(cx));
        subscriptions
    }

    fn follow_app(cx: &mut Context<Self>) -> Vec<Subscription> {
        let library = cx.global::<StudyHandle>().0.clone();
        let settings = cx.global::<SettingsHandle>().0.clone();
        let live_game = kchess_ui_board::live_game::handle(cx);
        let events = cx.global::<AppCore>().events.clone();
        vec![
            cx.subscribe(&settings, |this, _, _: &SettingsChanged, cx| {
                this.ask_cloud(cx);
                this.analyse_afresh(cx);
                this.redraw(cx);
            }),
            cx.observe(&crate::lichess_engines::handle(cx), |this, _, cx| {
                this.pick_lichess_engine(cx)
            }),
            cx.observe(&live_game, |this, _, cx| {
                this.search.disown();
                this.engine_changed(cx);
                let assisted = Self::assistance_allowed(cx);
                if assisted != this.assisted {
                    this.assisted = assisted;
                    this.follow_review(cx);
                    this.find_novelty(cx);
                    this.ask_what_people_play(cx);
                    this.redraw(cx);
                }
            }),
            cx.observe(&cx.global::<GameDbHandle>().0.clone(), |this, _, cx| {
                this.find_novelty(cx)
            }),
            cx.observe(&cx.global::<ReviewHandle>().0.clone(), |this, _, cx| {
                this.follow_review(cx);
                this.check_practice(cx);
                this.ask_what_people_play(cx);
                let reviewing = this.reviewing(cx).is_some();
                if reviewing != this.paused_for_review {
                    this.paused_for_review = reviewing;
                    this.analyse(cx);
                }
                this.redraw(cx);
            }),
            cx.observe(&library, |this, library, cx| {
                if !this.study.is_empty() && library.read(cx).study(&this.study).is_none() {
                    this.study.clear();
                    this.schedule_save(cx);
                    cx.notify();
                }
            }),
            cx.subscribe(&events, |this, _, event: &ClientEvent, cx| match event {
                ClientEvent::Event(CoreEvent::Analysis(update)) => this.receive(update.clone(), cx),
                ClientEvent::Reconnected => this.analyse_afresh(cx),
                _ => {}
            }),
        ]
    }

    fn lines_chosen(
        &mut self,
        state: &Entity<LinesChoice>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let row = state
            .read(cx)
            .selected_index(cx)
            .map_or(2, |index| index.row);
        let before = prefs_lines(cx);
        if before == row + 1 {
            return;
        }
        crate::prefs::set(cx, ViewPreference::AnalysisLines(Some(row + 1)));
        self.engine_changed(cx);
        let page = cx.entity().downgrade();
        crate::setting_notice::offer(
            text::analysis::ENGINE_LINES_CHANGED,
            move |window, cx| {
                page.update(cx, |page, cx| page.set_lines(before, window, cx))
                    .ok();
            },
            window,
            cx,
        );
    }
}
