use kchess_contracts::calls;
use kchess_contracts::types::{
    AnalysisRequestFields, AnalysisUpdate, BroadcastGame, EngineLine, GameResult,
};
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use std::collections::HashMap;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::h_flex;
use shakmaty::{Position as _, Square};

use super::WatchPage;
use super::broadcasts::{Broadcasts, setup_of};
use crate::board::Arrow;
use crate::core::AppCore;
use crate::game::tree::{analysis_context, format_eval};
use crate::game::view;
use crate::live_game::LiveGameHandle;
use crate::loading::Epoch;
use crate::position_engine::{EngineLook, PositionEngine};
use crate::prefs::{ViewPreference, ViewPreferences};
use crate::theme::Palette;
use crate::widgets::Choice;
use kchess_ui::icon;
use kchess_ui::theme::font::TextRole as _;

const PREVIEW_DEPTH: f64 = 12.;
const PREVIEW_TIME: Duration = Duration::from_millis(1500);

struct Preview {
    context: String,
    line: Option<EngineLine>,
}

pub(super) struct BroadcastEngine {
    pub(super) engine: PositionEngine,
    ready: bool,
    status_reads: Epoch,
    previews: HashMap<String, Preview>,
    previewing: Option<(String, String)>,
    preview_look: EngineLook,
    pub(super) variation_base: Option<Vec<String>>,
    pub(super) variation: Vec<String>,
    lines_select: Entity<SelectState<Vec<Choice>>>,
}

fn engine_of(page: &mut WatchPage) -> &mut PositionEngine {
    &mut page.broadcasts.engine.engine
}

fn context_of(game: &BroadcastGame) -> String {
    analysis_context(&game.start_fen, &game.moves)
}

pub(super) fn assistance(cx: &App) -> bool {
    cx.global::<LiveGameHandle>()
        .0
        .read(cx)
        .assistance_allowed()
}

impl BroadcastEngine {
    pub(super) fn new(window: &mut Window, cx: &mut Context<WatchPage>) -> BroadcastEngine {
        let lines = crate::prefs::get(cx)
            .broadcast_engine_lines
            .map_or(3, |lines| lines as usize)
            .clamp(1, 5);
        let lines_select = cx.new(|cx| {
            let choices: Vec<Choice> = (1..=5)
                .map(|count| Choice::new(count.to_string(), count.to_string()))
                .collect();
            let mut state = SelectState::new(choices, None, window, cx);
            state.set_selected_value(&SharedString::from(lines.to_string()), window, cx);
            state
        });
        cx.subscribe(
            &lines_select,
            |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                if let SelectEvent::Confirm(Some(count)) = event {
                    crate::prefs::set(
                        cx,
                        ViewPreference::BroadcastEngineLines(Some(
                            count.parse::<u32>().unwrap_or(3),
                        )),
                    );
                    this.engine_changed(cx);
                }
            },
        )
        .detach();
        BroadcastEngine {
            engine: PositionEngine::default(),
            ready: false,
            status_reads: Epoch::default(),
            previews: HashMap::new(),
            previewing: None,
            preview_look: EngineLook::default(),
            variation_base: None,
            variation: Vec::new(),
            lines_select,
        }
    }
}

impl Broadcasts {
    pub(super) fn history(&self) -> Vec<String> {
        if let Some(base) = &self.engine.variation_base {
            return base.iter().chain(&self.engine.variation).cloned().collect();
        }
        let moves = self
            .current()
            .map(|game| game.moves.clone())
            .unwrap_or_default();
        moves[..self.shown_ply().min(moves.len())].to_vec()
    }

    pub(super) fn terminal(&self) -> Option<GameResult> {
        let game = self.current()?;
        let history = self.history();
        let position = view::position_at(&setup_of(game), &history, history.len())?;
        if position.is_checkmate() {
            Some(GameResult::won_by(Some(!position.turn())))
        } else if position.is_stalemate() || position.is_insufficient_material() {
            Some(GameResult::Draw)
        } else {
            None
        }
    }

    pub(super) fn engine_ready(&self) -> bool {
        self.engine.ready
    }

    pub(super) fn engine_active(&self, cx: &App) -> bool {
        self.current().is_some()
            && self.engine.ready
            && crate::prefs::get(cx).broadcast_engine.unwrap_or(false)
            && assistance(cx)
    }

    pub(super) fn engine_arrows(&self, cx: &App) -> Vec<Arrow> {
        if !self.engine_active(cx)
            || !crate::prefs::get(cx)
                .broadcast_engine_arrows
                .unwrap_or(true)
        {
            return Vec::new();
        }
        self.engine
            .engine
            .lines()
            .iter()
            .enumerate()
            .filter_map(|(rank, line)| {
                let uci = line.pv.first()?;
                let square = |range: std::ops::Range<usize>| uci.get(range)?.parse::<Square>().ok();
                Some(Arrow::engine(square(0..2)?, square(2..4)?, rank))
            })
            .collect()
    }

    pub(super) fn grid_evaluation(&self, game: &BroadcastGame) -> (Option<EngineLine>, bool) {
        let id = game.id.as_str();
        let context = context_of(game);
        if self.current().is_none()
            && self
                .engine
                .previewing
                .as_ref()
                .is_some_and(|(previewing, at)| previewing == id && *at == context)
            && let Some(update) = &self.engine.engine.update
            && update.context == context
        {
            return (update.lines.first().cloned(), false);
        }
        match self.engine.previews.get(id) {
            Some(preview) if preview.context == context => {
                (preview.line.clone(), preview.line.is_none())
            }
            _ => (None, false),
        }
    }

    pub(super) fn return_to_game(&mut self) {
        self.engine.variation_base = None;
        self.engine.variation.clear();
    }
}

impl WatchPage {
    pub(super) fn read_engine_status(&mut self, cx: &mut Context<Self>) {
        let status = cx
            .global::<AppCore>()
            .request(calls::EngineStatus { variant: None });
        let turn = self.broadcasts.engine.status_reads.start();
        let task = cx.spawn(async move |this, cx| {
            let ready = status.await.is_ok_and(|status| status.ready);
            this.update(cx, |this, cx| {
                if !this.broadcasts.engine.status_reads.is_current(turn) {
                    return;
                }
                if this.broadcasts.engine.ready != ready {
                    this.broadcasts.engine.ready = ready;
                    this.broadcasts.engine.previews.clear();
                }
                this.engine_changed(cx);
            })
            .ok();
        });
        self.broadcasts.engine.status_reads.hold(task);
    }

    fn engine_request(
        &self,
        cx: &App,
    ) -> (Option<AnalysisRequestFields>, Option<(String, String)>) {
        let broadcasts = &self.broadcasts;
        let visible = self.shown && self.tab == super::Tab::Broadcasts;
        if !visible || !broadcasts.engine.ready || !assistance(cx) {
            return (None, None);
        }
        if let Some(game) = broadcasts.current() {
            if !broadcasts.engine_active(cx) || broadcasts.terminal().is_some() {
                return (None, None);
            }
            let history = broadcasts.history();
            let position = view::position_at(&setup_of(game), &history, history.len());
            let fen = position
                .as_ref()
                .map(kchess_domain::rules::make_fen)
                .unwrap_or_default();
            let request = AnalysisRequestFields {
                fen,
                lines: crate::prefs::get(cx)
                    .broadcast_engine_lines
                    .unwrap_or(3)
                    .clamp(1, 5),
                infinite: Some(
                    crate::prefs::get(cx)
                        .broadcast_engine_infinite
                        .unwrap_or(false),
                ),
                root_fen: Some(game.start_fen.clone()),
                moves: Some(history),
                client_id: None,
                variant: None,
                lichess_engine: None,
                beside: None,
            };
            return (Some(request), None);
        }
        if broadcasts.tour.is_none()
            || !crate::prefs::get(cx)
                .broadcast_grid_evaluations
                .unwrap_or(true)
        {
            return (None, None);
        }
        let next = broadcasts.games.iter().find(|game| {
            game.ongoing
                && broadcasts
                    .engine
                    .previews
                    .get(&game.id)
                    .is_none_or(|preview| preview.context != context_of(game))
        });
        let Some(game) = next else {
            return (None, None);
        };
        let request = AnalysisRequestFields {
            fen: game.fen.clone(),
            lines: 1,
            infinite: None,
            root_fen: Some(game.start_fen.clone()),
            moves: Some(game.moves.clone()),
            client_id: None,
            variant: None,
            lichess_engine: None,
            beside: None,
        };
        let previewing = (game.id.clone(), context_of(game));
        (Some(request), Some(previewing))
    }

    pub(super) fn engine_changed(&mut self, cx: &mut Context<Self>) {
        let (request, previewing) = self.engine_request(cx);
        if previewing != self.broadcasts.engine.previewing {
            self.broadcasts.engine.previewing = previewing.clone();
            if previewing.is_some() {
                self.broadcasts
                    .engine
                    .preview_look
                    .start(PREVIEW_TIME, Self::finish_preview, cx);
            } else {
                self.broadcasts.engine.preview_look.clear();
            }
        }
        let engine = &mut self.broadcasts.engine.engine;
        engine.search(request, engine_of, cx);
        self.broadcasts.redraw(cx);
        cx.notify();
    }

    fn finish_preview(&mut self, cx: &mut Context<Self>) {
        let engine = &mut self.broadcasts.engine;
        let Some((id, context)) = engine.previewing.take() else {
            return;
        };
        engine.preview_look.clear();
        let line = engine
            .engine
            .update
            .as_ref()
            .filter(|update| update.context == context)
            .and_then(|update| update.lines.first().cloned());
        engine.previews.insert(id, Preview { context, line });
        self.engine_changed(cx);
    }

    pub(super) fn engine_update(&mut self, update: &AnalysisUpdate, cx: &mut Context<Self>) {
        if !self.broadcasts.engine.engine.receive(update) {
            return;
        }
        let previewing = self.broadcasts.engine.previewing.clone();
        if let Some((_, context)) = previewing {
            if update.context == context {
                self.broadcasts
                    .engine
                    .preview_look
                    .reported(Self::finish_preview, cx);
            }
            let engine = &self.broadcasts.engine.engine;
            let reached =
                update.context == context && (update.depth >= PREVIEW_DEPTH || update.done);
            if reached || engine.error.is_some() {
                return self.finish_preview(cx);
            }
        }
        self.broadcasts.redraw(cx);
        cx.notify();
    }

    pub(super) fn engine_games_changed(&mut self, cx: &mut Context<Self>) {
        let ids: std::collections::HashSet<String> = self
            .broadcasts
            .games
            .iter()
            .map(|game| game.id.clone())
            .collect();
        self.broadcasts
            .engine
            .previews
            .retain(|id, _| ids.contains(id));
        self.engine_changed(cx);
    }

    pub(super) fn toggle_broadcast_engine(&mut self, cx: &mut Context<Self>) -> bool {
        if self.broadcasts.current().is_none() || !self.broadcasts.engine.ready || !assistance(cx) {
            return false;
        }
        let on = crate::prefs::get(cx).broadcast_engine.unwrap_or(false);
        crate::prefs::set(cx, ViewPreference::BroadcastEngine(Some(!on)));
        self.engine_changed(cx);
        true
    }

    fn explore(&mut self, pv: &[String], at: usize, cx: &mut Context<Self>) {
        if !assistance(cx) {
            return;
        }
        if self.broadcasts.engine.variation_base.is_none() {
            self.broadcasts.engine.variation_base = Some(self.broadcasts.history());
        }
        let end = (at + 1).min(pv.len());
        self.broadcasts
            .engine
            .variation
            .extend_from_slice(&pv[..end]);
        self.engine_changed(cx);
    }

    fn engine_status(&self, cx: &App) -> String {
        let broadcasts = &self.broadcasts;
        if !assistance(cx) {
            return text::watch::ANALYSIS_PAUSED_DURING_YOUR_GAME.into();
        }
        if !broadcasts.engine.ready {
            return text::watch::ENGINE_UNAVAILABLE.into();
        }
        if let Some(error) = &broadcasts.engine.engine.error {
            return text::said(error);
        }
        if !crate::prefs::get(cx).broadcast_engine.unwrap_or(false) {
            return text::watch::OFF.into();
        }
        if let Some(result) = broadcasts.terminal() {
            return if result == GameResult::Draw {
                text::watch::DRAWN_POSITION.into()
            } else {
                text::watch::CHECKMATE.into()
            };
        }
        match &broadcasts.engine.engine.update {
            None => text::watch::STARTING.into(),
            Some(update) => text::watch::depth(
                &update.depth,
                if broadcasts.engine.engine.busy {
                    "…"
                } else {
                    ""
                },
            ),
        }
    }

    pub(super) fn broadcast_eval_bar(&self, cx: &App) -> Option<AnyElement> {
        let broadcasts = &self.broadcasts;
        (broadcasts.engine_active(cx) && crate::prefs::get(cx).broadcast_engine_bar.unwrap_or(true))
            .then(|| {
                div()
                    .id("broadcast-eval-bar")
                    .test_support()
                    .pb(crate::board::outside_gutter(cx))
                    .child(crate::engine_view::eval_bar(
                        broadcasts.engine.engine.best(),
                        broadcasts.orientation,
                        broadcasts.terminal(),
                    ))
                    .into_any_element()
            })
    }

    fn engine_head(
        &self,
        score: String,
        (active, allowed, on): (bool, bool, bool),
        settings: Popover,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> Div {
        let error = self.broadcasts.engine.engine.error.is_some();
        h_flex()
            .gap(space::S)
            .child(
                Switch::new("broadcast-engine")
                    .large()
                    .checked(on && allowed)
                    .disabled(!allowed)
                    .accessibility_label(text::watch::BROADCAST_ENGINE_ANALYSIS)
                    .tooltip(text::watch::TURN_THE_ENGINE_ON_OR_OFF)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_broadcast_engine(cx);
                    })),
            )
            .child(
                div()
                    .min_w(px(60.))
                    .text_heading()
                    .text_color(if active { palette.text } else { palette.dimmed })
                    .child(score),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(font::SMALL)
                            .font_weight(FontWeight::MEDIUM)
                            .child(text::watch::STOCKFISH),
                    )
                    .child(
                        div()
                            .text_size(font::CAPTION)
                            .truncate()
                            .text_color(if error {
                                palette.error
                            } else {
                                palette.text_muted
                            })
                            .child(self.engine_status(cx)),
                    ),
            )
            .child(settings)
    }

    pub(super) fn broadcast_engine_panel(
        &self,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> impl IntoElement {
        let broadcasts = &self.broadcasts;
        let active = broadcasts.engine_active(cx);
        let allowed = assistance(cx) && broadcasts.engine.ready;
        let on = crate::prefs::get(cx).broadcast_engine.unwrap_or(false);
        let terminal = broadcasts.terminal();
        let score = if active {
            terminal
                .map(|result| crate::engine_view::result_score(result).to_string())
                .unwrap_or_else(|| format_eval(broadcasts.engine.engine.best()))
        } else {
            "—".into()
        };
        let settings = engine_settings(
            cx.entity().downgrade(),
            broadcasts.engine.lines_select.clone(),
        );
        let error = broadcasts.engine.engine.error.is_some();
        let head = self.engine_head(score, (active, allowed, on), settings, palette, cx);
        let page = cx.entity().downgrade();
        v_flex()
            .id("broadcast-engine")
            .flex_none()
            .gap(space::S)
            .aria_label(text::watch::BROADCAST_ENGINE_ANALYSIS)
            .child(head)
            .when(error && active, |panel| {
                panel.child(
                    Button::new("broadcast-engine-retry")
                        .outline()
                        .small()
                        .icon(icon("refresh-cw"))
                        .label(text::watch::TRY_THE_ENGINE_AGAIN)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.broadcasts.engine.engine.retry(engine_of, cx);
                            cx.notify();
                        })),
                )
            })
            .when(active, |panel| {
                let fen = {
                    let history = broadcasts.history();
                    broadcasts
                        .current()
                        .and_then(|game| {
                            view::position_at(&setup_of(game), &history, history.len())
                        })
                        .as_ref()
                        .map(kchess_domain::rules::make_fen)
                        .unwrap_or_default()
                };
                panel.child(crate::engine_view::engine_lines(
                    crate::engine_view::EngineLines {
                        beside: false,
                        fen: &fen,
                        variant: kchess_domain::variant::Variant::Standard,
                        orientation: broadcasts.orientation,
                        lines: broadcasts.engine.engine.lines(),
                        wanted: crate::prefs::get(cx)
                            .broadcast_engine_lines
                            .map_or(3, |lines| lines as usize)
                            .clamp(1, 5),
                        searching: broadcasts.engine.engine.searching(),
                        ended: terminal
                            .map(|_| text::watch::NOTHING_TO_ANALYSE)
                            .map(kchess_ui::text::Message::as_str),
                    },
                    std::rc::Rc::new(move |pv: &[String], at, _: &mut Window, cx: &mut App| {
                        page.update(cx, |page, cx| page.explore(pv, at, cx)).ok();
                    }),
                    palette,
                    crate::notation::figurine(cx),
                ))
            })
            .when(broadcasts.engine.variation_base.is_some(), |panel| {
                panel.child(
                    Button::new("broadcast-return")
                        .small()
                        .icon(icon("undo-2"))
                        .label(text::watch::RETURN_TO_GAME)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.broadcasts.return_to_game();
                            this.engine_changed(cx);
                        })),
                )
            })
    }
}

fn engine_settings(
    page: WeakEntity<WatchPage>,
    lines_select: Entity<SelectState<Vec<Choice>>>,
) -> Popover {
    Popover::new("broadcast-engine-settings")
        .anchor(Anchor::TopRight)
        .trigger(
            Button::new("broadcast-engine-settings-button")
                .ghost()
                .small()
                .size(kchess_ui::widgets::ICON_TARGET)
                .icon(icon("settings-2"))
                .accessibility_label(text::watch::BROADCAST_ANALYSIS_SETTINGS),
        )
        .content(move |_, _, cx| {
            v_flex()
                .w(px(240.))
                .gap(space::M)
                .p(space::XS)
                .child(
                    h_flex()
                        .justify_between()
                        .child(div().text_size(font::LARGE).child(text::watch::LINES))
                        .child(
                            div().w(px(96.)).child(
                                Select::new(&lines_select)
                                    .small()
                                    .accessibility_label(text::watch::BROADCAST_ENGINE_LINES),
                            ),
                        ),
                )
                .child(engine_toggle(
                    &page,
                    "broadcast-bar",
                    |prefs| prefs.broadcast_engine_bar,
                    ViewPreference::BroadcastEngineBar,
                    text::watch::EVALUATION_BAR.as_str(),
                    true,
                    cx,
                ))
                .child(engine_toggle(
                    &page,
                    "broadcast-arrows",
                    |prefs| prefs.broadcast_engine_arrows,
                    ViewPreference::BroadcastEngineArrows,
                    text::watch::BEST_MOVE_ARROWS.as_str(),
                    true,
                    cx,
                ))
                .child(engine_toggle(
                    &page,
                    "broadcast-infinite",
                    |prefs| prefs.broadcast_engine_infinite,
                    ViewPreference::BroadcastEngineInfinite,
                    text::watch::INFINITE_ANALYSIS.as_str(),
                    false,
                    cx,
                ))
        })
}

fn engine_toggle(
    page: &WeakEntity<WatchPage>,
    id: &'static str,
    kept: fn(&ViewPreferences) -> Option<bool>,
    keep: fn(Option<bool>) -> ViewPreference,
    label: &'static str,
    default: bool,
    cx: &App,
) -> Div {
    let page = page.clone();
    crate::widgets::labelled_switch(
        id,
        label,
        kept(crate::prefs::get(cx)).unwrap_or(default),
        false,
        move |on, _, cx| {
            crate::prefs::set(cx, keep(Some(*on)));
            page.update(cx, |page, cx| page.engine_changed(cx)).ok();
        },
    )
    .text_size(font::LARGE)
}
