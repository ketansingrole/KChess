use super::position::{game_over, result_of};
use super::*;
use crate::prefs::ViewPreference;
use kchess_contracts::calls;
use kchess_contracts::check::{Bounded, Position};
use kchess_contracts::types::{AnalysisReason, EngineLine, LichessEngineChoice};
use kchess_games::analysis::{Plan, Wanted};
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;
use kchess_ui_app::log::ResultExt as _;
use shakmaty::Position as _;

impl AnalysisPage {
    #[cfg(any(test, feature = "test-support"))]
    pub fn engine_text(&self, cx: &App) -> String {
        self.engine_status(cx)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn engine_target(&self) -> (String, String) {
        (self.engine_fen(), self.subject().context())
    }

    pub fn engine_on(cx: &App) -> bool {
        crate::prefs::get(cx).analysis_engine.unwrap_or(true)
    }

    pub(super) fn hides_engine(&self) -> bool {
        self.computer.is_some()
            || self
                .quiz
                .as_ref()
                .is_some_and(questions::Quiz::hides_answer)
            || self
                .practice
                .as_ref()
                .is_some_and(practice::Practice::hides_engine)
    }

    pub(super) fn assistance_allowed(cx: &App) -> bool {
        kchess_ui_board::live_game::handle(cx)
            .read(cx)
            .assistance_allowed()
    }

    pub(super) fn pause(cx: &App) -> Option<Pause> {
        kchess_ui_board::live_game::handle(cx).read(cx).pause()
    }

    pub(crate) fn engine_ready(&self) -> bool {
        self.engine.local_ready() == Some(true)
    }

    pub(super) fn analysis_ready(&self) -> bool {
        self.engine.ready()
    }

    fn chosen_lichess_engine(&self, cx: &App) -> Option<LichessEngineChoice> {
        let choice = crate::prefs::get(cx).analysis_lichess_engine.clone()?;
        let variant = self
            .fairy_variant()
            .map_or("chess", |variant| variant.as_str());
        crate::lichess_engines::handle(cx)
            .read(cx)
            .find(&choice)
            .filter(|registered| registered.engine.variants.iter().any(|v| v == variant))
            .map(crate::lichess_engines::Registered::choice)
    }

    fn follow_lichess_engine(&mut self, cx: &App) -> bool {
        let chosen = self.chosen_lichess_engine(cx);
        let changed = self.engine.choose_remote(chosen);
        if changed {
            self.search.update = None;
        }
        changed
    }

    pub(super) fn pick_lichess_engine(&mut self, cx: &mut Context<Self>) {
        if self.follow_lichess_engine(cx) {
            self.engine_changed(cx);
        }
    }

    pub(crate) fn attach(&mut self, cx: &mut Context<Self>) {
        if self.attached {
            return;
        }
        self.attached = true;
        cx.notify();
        let status = cx
            .global::<AppCore>()
            .request(calls::EngineStatus { variant: None });
        cx.spawn(async move |this, cx| {
            let status = status.await.warn_on_err();
            this.update(cx, |this, cx| {
                this.engine.status(status);
                this.engine_changed(cx);
            })
            .ok();
        })
        .detach();
        let engines = crate::lichess_engines::handle(cx);
        if engines.read(cx).engines.is_none()
            && crate::prefs::get(cx).analysis_lichess_engine.is_some()
        {
            engines.update(cx, |engines, cx| engines.refresh(cx));
        }
        self.ask_cloud(cx);
        self.analyse(cx);
    }

    pub(crate) fn detach(&mut self, cx: &mut Context<Self>) {
        if !self.attached {
            return;
        }
        self.attached = false;
        self.cloud_task = None;
        self.cloud.stop();
        self.stop_computer_practice(cx);
        self.follow_deep_analysis(cx);
        self.search.stop(true, cx);
        cx.notify();
    }

    pub(super) fn engine_changed(&mut self, cx: &mut Context<Self>) {
        self.analyse(cx);
        self.ask_cloud(cx);
        self.redraw(cx);
    }

    pub(super) fn analyse_afresh(&mut self, cx: &mut Context<Self>) {
        self.search.disown();
        self.analyse(cx);
    }

    pub(super) fn analyse(&mut self, cx: &mut Context<Self>) {
        if self.deep.is_some() {
            self.follow_deep_analysis(cx);
            return;
        }
        if !self.attached {
            return;
        }
        self.follow_lichess_engine(cx);
        let position = self.position();
        let over = game_over(position.as_ref()).is_some();
        let second = self.second_engine(cx);
        self.engine
            .choose_second(second.as_deref().unwrap_or_default());
        let wanted = Wanted {
            beside: second.is_some(),
            engine_on: Self::engine_on(cx),
            lines: prefs_lines(cx),
            infinite: crate::prefs::get(cx).analysis_infinite.unwrap_or(false),
            allowed: Self::assistance_allowed(cx)
                && self.reviewing(cx).is_none()
                && self.computer.is_none()
                && !self
                    .quiz
                    .as_ref()
                    .is_some_and(questions::Quiz::hides_answer),
            legal_moves: position
                .filter(|_| !over)
                .map_or(0, |position| position.legal_moves().len()),
        };
        match self.engine.plan(&self.subject(), &wanted) {
            Plan::Search(asked) => self.search.search_unless_running(
                Some(*asked),
                |page: &mut AnalysisPage| &mut page.search,
                cx,
            ),
            Plan::Settled => self.search.stop(false, cx),
            Plan::Rest { release_engine } => self.search.stop(release_engine, cx),
        }
        cx.notify();
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn engine_search(&self) -> (Option<u64>, bool) {
        (self.search.started(), self.search.busy)
    }

    pub(super) fn receive(&mut self, update: AnalysisUpdate, cx: &mut Context<Self>) {
        if self.deep.is_some() {
            self.deep_reported(&update, cx);
            return;
        }
        if !self.search.receive(&update) {
            return;
        }
        self.remember(&update);
        self.redraw(cx);
    }

    pub(super) fn remember(&mut self, update: &AnalysisUpdate) {
        self.engine.remember(update);
    }

    pub(super) fn evaluation(&self, cx: &App) -> Option<&AnalysisUpdate> {
        if !Self::assistance_allowed(cx) {
            return None;
        }
        self.engine
            .shown(self.search.update.as_ref(), &self.subject())
    }

    pub(super) fn ask_cloud(&mut self, cx: &mut Context<Self>) {
        self.cloud_task = None;
        let cloud_on = cx
            .global::<SettingsHandle>()
            .0
            .read(cx)
            .settings
            .core
            .cloud_eval;
        if !self.attached
            || !cloud_on
            || !self.standard_rules()
            || !Self::assistance_allowed(cx)
            || game_over(self.position().as_ref()).is_some()
        {
            self.cloud.stop();
            return;
        }
        let fen = self.node().fen.clone();
        let turn = self.cloud.begin(&fen);
        let lines = prefs_lines(cx).clamp(1, 5);
        let core = cx.global::<AppCore>().clone();
        self.cloud_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CLOUD_DELAY).await;
            this.update(cx, |this, cx| {
                if this.cloud.asked(turn) {
                    cx.notify();
                }
            })
            .ok();
            let answer = core
                .lookup(calls::build(|| {
                    Ok(calls::CloudEval {
                        fen: Position::new(fen)?,
                        lines: Bounded::new(lines as u64)?,
                    })
                }))
                .await;
            this.update(cx, |this, cx| {
                let answer = answer.map_err(|cause| {
                    crate::log::write(
                        Level::Warn,
                        "analysis",
                        &format!("cloud evaluation failed: {}", cause.message),
                    );
                    cause.said
                });
                if !this.cloud.answered(turn, answer) {
                    return;
                }
                this.redraw(cx);
            })
            .ok();
        }));
    }

    pub(super) fn cloud_lines(&self, cx: &App) -> Vec<EngineLine> {
        if !Self::assistance_allowed(cx) {
            return Vec::new();
        }
        self.cloud.lines(&self.node().fen)
    }

    pub(super) fn using_cloud(&self, cx: &App) -> bool {
        (!Self::engine_on(cx) || !self.analysis_ready())
            && self.threat_position().is_none()
            && !self.cloud_lines(cx).is_empty()
    }

    pub(super) fn bar_line(&self, cx: &App) -> Option<EngineLine> {
        if self.threat_position().is_some() {
            return self
                .engine
                .kept(&self.subject().played_context())?
                .lines
                .first()
                .cloned();
        }
        self.lines(cx).first().cloned()
    }

    pub(super) fn lines(&self, cx: &App) -> Vec<EngineLine> {
        if self.using_cloud(cx) {
            self.cloud_lines(cx)
        } else {
            self.evaluation(cx)
                .map(|update| update.lines.clone())
                .unwrap_or_default()
        }
    }

    pub(super) fn play_line(&mut self, pv: &[String], up_to: usize, cx: &mut Context<Self>) {
        let line = &pv[..pv.len().min(up_to + 1)];
        for (index, uci) in line.iter().enumerate() {
            self.quiet_moves = index + 1 < line.len();
            let kept = self.play(uci, cx);
            self.quiet_moves = false;
            if !kept {
                break;
            }
        }
    }

    pub(super) fn play_best(&mut self, cx: &mut Context<Self>) {
        if self.hides_engine() || self.threat_position().is_some() {
            return;
        }
        let best = self
            .lines(cx)
            .first()
            .and_then(|line| line.pv.first().cloned());
        if let Some(uci) = best {
            self.play(&uci, cx);
        }
    }

    pub(super) fn engine_status(&self, cx: &App) -> String {
        if self.using_cloud(cx)
            && let Some(cloud) = self.cloud.of(&self.node().fen)
        {
            return cloud_status(cloud.depth, cloud.knodes);
        }
        match self.engine.local_ready() {
            _ if self.engine.remote().is_some() => {}
            None => return String::new(),
            Some(false) => return kchess_ui_nav::engine_setup::TITLE.into(),
            Some(true) => {}
        }
        if let Some(error) = &self.search.error {
            return text::said(error);
        }
        if !Self::engine_on(cx) {
            return text::analysis::ENGINE_OFF.into();
        }
        if let Some(over) = game_over(self.position().as_ref()) {
            return over.into();
        }
        if let Some(pause) = Self::pause(cx) {
            return pause.text().into();
        }
        let infinite = crate::prefs::get(cx).analysis_infinite.unwrap_or(false);
        search_status(
            self.threat_position().is_some(),
            self.evaluation(cx),
            infinite,
        )
    }

    pub(super) fn render_engine(
        &self,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> impl IntoElement {
        let engine_on = Self::engine_on(cx);
        let allowed = Self::assistance_allowed(cx);
        let using_cloud = self.using_cloud(cx);
        let lines = self.lines(cx);
        let position = self.position();
        let over = game_over(position.as_ref());
        let result = over.and(position.as_ref()).map(result_of);
        let score = if !engine_on && !using_cloud {
            "—".to_string()
        } else {
            result
                .map(|result| crate::engine_view::result_score(result).to_string())
                .unwrap_or_else(|| format_eval(lines.first()))
        };
        let settings = cx.global::<SettingsHandle>().0.read(cx).settings.clone();
        let cloud_on = settings.core.cloud_eval;
        let lines_choice = self.lines_choice.clone();
        let page = cx.entity().downgrade();
        let settings_button = Popover::new("engine-settings")
            .anchor(Anchor::TopRight)
            .trigger(
                Button::new("engine-settings-button")
                    .ghost()
                    .small()
                    .size(kchess_ui::widgets::ICON_TARGET)
                    .icon(icon("settings-2"))
                    .tooltip(text::analysis::ENGINE_SETTINGS)
                    .accessibility_label(text::analysis::ENGINE_SETTINGS),
            )
            .content(move |_, _, cx| engine_settings(&page, &lines_choice, cx));
        let status = self.engine_status(cx);
        let head = crate::engine_view::engine_head(
            crate::engine_view::EngineHead {
                switch: Switch::new("engine-on")
                    .large()
                    .checked(engine_on)
                    .disabled(!self.analysis_ready() || !allowed)
                    .accessibility_label(text::analysis::ENGINE_ANALYSIS)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_engine(cx)))
                    .into_any_element(),
                score: score.into(),
                live: engine_on || using_cloud,
                busy: engine_on && self.search.busy,
                status: status.into(),
                failed: self.search.error.is_some(),
                after_status: (Self::pause(cx) == Some(Pause::Unverified))
                    .then(|| check_again_button("engine-check-again").into_any_element()),
                actions: Some(settings_button.into_any_element()),
            },
            palette,
        );
        let threat = self.threat_position().is_some();
        let cloud_line = (cloud_on && allowed && !using_cloud && !threat)
            .then(|| self.render_cloud_line(cx, palette));
        let body: Option<AnyElement> = if self.engine.local_ready() == Some(false)
            && self.engine.remote().is_none()
            && !using_cloud
        {
            Some(setup_stockfish(palette))
        } else if allowed && (engine_on || using_cloud) {
            Some(
                {
                    let page = cx.entity().downgrade();
                    crate::engine_view::engine_lines(
                        crate::engine_view::EngineLines {
                            beside: false,
                            fen: &self.engine_fen(),
                            variant: self.root.variant(),
                            orientation: self.orientation,
                            lines: &lines,
                            pending: if using_cloud { 0 } else { prefs_lines(cx) },
                            ended: over
                                .map(|_| text::analysis::NOTHING_TO_ANALYSE)
                                .map(kchess_ui::text::Message::as_str),
                        },
                        std::rc::Rc::new(move |pv: &[String], at, _: &mut Window, cx: &mut App| {
                            if !threat {
                                page.update(cx, |page, cx| page.play_line(pv, at, cx)).ok();
                            }
                        }),
                        palette,
                        crate::notation::figurine(cx),
                    )
                }
                .into_any_element(),
            )
        } else {
            None
        };
        let second = (allowed && engine_on && over.is_none())
            .then(|| self.render_second_engine(cx, palette))
            .flatten();
        v_flex()
            .flex_none()
            .gap(space::S)
            .child(head)
            .children(cloud_line)
            .children(body)
            .children(second)
    }
}

impl AnalysisPage {
    fn render_cloud_line(&self, cx: &Context<Self>, palette: &Palette) -> Div {
        let cloud_lines = self.cloud_lines(cx);
        let text: AnyElement = match cloud_lines.first() {
            Some(best) => {
                let pv = best.pv.clone();
                let first = pv_san(&self.node().fen, &pv, 1, self.root.variant())
                    .first()
                    .map(|played| played.san.clone())
                    .unwrap_or_default();
                h_flex()
                    .gap(space::XS)
                    .child(widgets::spoken(text::analysis::lichess_cloud_at_depth(
                        format_eval(Some(best)),
                        self.cloud
                            .of(&self.node().fen)
                            .map(|cloud| cloud.depth)
                            .unwrap_or_default(),
                    )))
                    .child(
                        div()
                            .id("cloud-play")
                            .test_support()
                            .role(Role::Button)
                            .keyboard_focus(palette.primary)
                            .aria_label(text::analysis::play(&first))
                            .underline()
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| this.play_line(&pv, 0, cx)))
                            .child(text::analysis::play_2(&first)),
                    )
                    .into_any_element()
            }
            None => widgets::spoken(if self.cloud.asking() {
                text::analysis::ASKING_LICHESS_CLOUD.to_string()
            } else {
                self.cloud
                    .error()
                    .map(text::said)
                    .unwrap_or_else(|| text::analysis::LICHESS_CLOUD_HAS_NO_EVALUATION_OF.into())
            })
            .into_any_element(),
        };
        h_flex()
            .gap(space::XS)
            .text_size(font::SMALL)
            .text_color(palette.text_muted)
            .child(icon("cloud").size(icon_size::TINY))
            .child(text)
    }
}

fn engine_settings(
    page: &WeakEntity<AnalysisPage>,
    lines_choice: &Entity<SelectState<Vec<SharedString>>>,
    cx: &mut App,
) -> Div {
    let engine_on = AnalysisPage::engine_on(cx);
    let infinite = crate::prefs::get(cx).analysis_infinite.unwrap_or(false);
    let arrows = crate::prefs::get(cx).analysis_arrows.unwrap_or(true);
    let cloud_on = cx
        .global::<SettingsHandle>()
        .0
        .read(cx)
        .settings
        .core
        .cloud_eval;
    let allowed = AnalysisPage::assistance_allowed(cx);
    let palette = *cx.global::<Palette>();
    let (on_infinite, on_arrows, on_threat) = (page.clone(), page.clone(), page.clone());
    let threat = page.upgrade().is_some_and(|page| page.read(cx).threat);
    let described = |title: &'static str, hint: Option<&'static str>| {
        crate::widgets::setting_info(title, hint.map(SharedString::new_static), &palette).flex_1()
    };
    v_flex()
        .w(px(260.))
        .gap(space::M)
        .p(space::XS)
        .children(engine_choice(page, cx).map(|choice| {
            crate::widgets::setting_row(described(text::analysis::ENGINE.as_str(), None), choice)
        }))
        .child(crate::widgets::setting_row(
            described(
                text::analysis::SECOND_ENGINE.as_str(),
                Some(text::analysis::A_SECOND_ENGINE_ON_THE_SAME_POSITION.as_str()),
            ),
            second_engine::choice(page, cx),
        ))
        .child(crate::widgets::setting_row(
            described(
                text::analysis::INFINITE_ANALYSIS.as_str(),
                Some(text::analysis::KEEP_SEARCHING_PAST_DEPTH_26.as_str()),
            ),
            infinite_switch(on_infinite.clone(), infinite, engine_on),
        ))
        .child(crate::widgets::setting_row(
            described(text::analysis::SHOW_ENGINE_ARROWS.as_str(), None),
            arrows_switch(on_arrows.clone(), arrows, engine_on),
        ))
        .child(crate::widgets::setting_row(
            described(
                text::analysis::SHOW_THREAT.as_str(),
                Some(text::analysis::THE_OPPONENTS_BEST_MOVE_IF_IT.as_str()),
            ),
            Switch::new("threat")
                .large()
                .checked(threat)
                .disabled(!engine_on)
                .accessibility_label(text::analysis::SHOW_THREAT)
                .on_click(move |_, _, cx| {
                    on_threat.update(cx, |page, cx| page.toggle_threat(cx)).ok();
                }),
        ))
        .child(crate::widgets::setting_row(
            described(
                text::analysis::LICHESS_CLOUD_EVALUATION.as_str(),
                Some(text::analysis::SENDS_POSITIONS_TO_LICHESS.as_str()),
            ),
            Switch::new("cloud")
                .large()
                .checked(cloud_on)
                .disabled(!allowed)
                .accessibility_label(text::analysis::LICHESS_CLOUD_EVALUATION)
                .on_click(|on, _, cx| {
                    let on = *on;
                    crate::settings::change(cx, move |s| s.core.cloud_eval = on);
                }),
        ))
        .child(crate::widgets::setting_row(
            described(text::analysis::ENGINE_LINES.as_str(), None),
            div().w(px(112.)).child(
                Select::new(lines_choice)
                    .small()
                    .disabled(!engine_on && !cloud_on)
                    .accessibility_label(text::analysis::ENGINE_LINES),
            ),
        ))
}

fn infinite_switch(page: WeakEntity<AnalysisPage>, infinite: bool, engine_on: bool) -> Switch {
    Switch::new("infinite")
        .large()
        .checked(infinite)
        .disabled(!engine_on)
        .accessibility_label(text::analysis::INFINITE_ANALYSIS)
        .on_click(move |on, window, cx| {
            let on = *on;
            let set = {
                let page = page.clone();
                move |on: bool, cx: &mut App| {
                    crate::prefs::set(cx, ViewPreference::AnalysisInfinite(Some(on)));
                    page.update(cx, |page, cx| page.engine_changed(cx)).ok();
                }
            };
            set(on, cx);
            crate::setting_notice::offer(
                crate::setting_notice::switched(text::analysis::INFINITE_ANALYSIS.as_str(), on),
                move |_, cx| set(!on, cx),
                window,
                cx,
            );
        })
}

fn arrows_switch(page: WeakEntity<AnalysisPage>, arrows: bool, engine_on: bool) -> Switch {
    Switch::new("arrows")
        .large()
        .checked(arrows)
        .disabled(!engine_on)
        .accessibility_label(text::analysis::SHOW_ENGINE_ARROWS)
        .on_click(move |on, window, cx| {
            let on = *on;
            let set = {
                let page = page.clone();
                move |on: bool, cx: &mut App| {
                    crate::prefs::set(cx, ViewPreference::AnalysisArrows(Some(on)));
                    page.update(cx, |page, cx| page.redraw(cx)).ok();
                }
            };
            set(on, cx);
            crate::setting_notice::offer(
                crate::setting_notice::switched(text::analysis::ENGINE_ARROWS.as_str(), on),
                move |_, cx| set(!on, cx),
                window,
                cx,
            );
        })
}

fn setup_stockfish(palette: &Palette) -> AnyElement {
    v_flex()
        .gap(space::S_NUDGE)
        .text_size(font::SMALL)
        .text_color(palette.text_muted)
        .child(kchess_ui_nav::engine_setup::detail(
            text::analysis::TO_SEE_EVALUATIONS.as_str(),
        ))
        .child(kchess_ui_nav::engine_setup::actions("engine-setup", None))
        .into_any_element()
}

impl AnalysisPage {
    pub(super) fn set_lines(&mut self, count: usize, window: &mut Window, cx: &mut Context<Self>) {
        crate::prefs::set(cx, ViewPreference::AnalysisLines(Some(count)));
        self.lines_choice.update(cx, |choice, cx| {
            choice.set_selected_index(Some(IndexPath::new(count - 1)), window, cx);
        });
        self.engine_changed(cx);
    }
}

fn cloud_status(depth: u64, knodes: u64) -> String {
    text::analysis::lichess_cloud_depth_m_nodes(depth, &((knodes as f64 / 1000.).round()))
}

pub(super) fn search_status(
    threat: bool,
    update: Option<&AnalysisUpdate>,
    infinite: bool,
) -> String {
    let threat = if threat {
        text::analysis::THREAT
    } else {
        kchess_ui::text::Message::verbatim("")
    };
    let Some(update) = update else {
        return text::analysis::starting(threat);
    };
    let depth = text::analysis::depth(&update.depth, if infinite { "" } else { "/26" });
    let nps = update.nps.unwrap_or_default();
    let speed = if nps >= 1e6 {
        text::analysis::m_nodes_s(kchess_ui::locale::decimal(nps / 1e6, 1))
    } else if nps > 0. {
        text::analysis::k_nodes_s(&((nps / 1000.).round()))
    } else {
        String::new()
    };
    let tail = if update.reason == Some(AnalysisReason::Interrupted) {
        text::analysis::INTERRUPTED_RETRY_OR_CHANGE_POSITION
    } else if update.done {
        text::Message::verbatim("")
    } else {
        text::Message::verbatim("…")
    };
    format!("{threat}{depth}{speed}{tail}")
}

pub(super) fn prefs_lines(cx: &App) -> usize {
    crate::prefs::get(cx)
        .analysis_lines
        .unwrap_or(3)
        .clamp(1, 5)
}

fn engine_choice(page: &WeakEntity<AnalysisPage>, cx: &App) -> Option<AnyElement> {
    let engines = crate::lichess_engines::handle(cx)
        .read(cx)
        .engines
        .clone()
        .filter(|engines| !engines.is_empty())?;
    let several = engines
        .iter()
        .any(|registered| registered.account != engines[0].account);
    let chosen = crate::prefs::get(cx).analysis_lichess_engine.clone();
    let current = chosen
        .as_ref()
        .and_then(|choice| {
            engines
                .iter()
                .find(|registered| registered.choice() == *choice)
        })
        .cloned();
    let label: SharedString = current
        .as_ref()
        .map_or(text::analysis::THIS_COMPUTER.text(), |registered| {
            registered.engine.name.clone().into()
        });
    let page = page.clone();
    Some(
        Button::new("analysis-engine-choice")
            .outline()
            .small()
            .label(label.clone())
            .accessibility_label(SharedString::from(text::analysis::engine_2(&label)))
            .dropdown_menu(move |menu, _, _| {
                let pick = |choice: Option<LichessEngineChoice>| {
                    let page = page.clone();
                    move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                        crate::prefs::set(
                            cx,
                            ViewPreference::AnalysisLichessEngine(choice.clone()),
                        );
                        page.update(cx, |page, cx| page.pick_lichess_engine(cx))
                            .ok();
                    }
                };
                let menu = menu.item(
                    PopupMenuItem::new(text::analysis::THIS_COMPUTER)
                        .checked(current.is_none())
                        .on_click(pick(None)),
                );
                engines.iter().fold(menu, |menu, registered| {
                    let name = if several {
                        format!("{} · @{}", registered.engine.name, registered.account)
                    } else {
                        registered.engine.name.clone()
                    };
                    menu.item(
                        PopupMenuItem::new(name)
                            .checked(current.as_ref() == Some(registered))
                            .on_click(pick(Some(registered.choice()))),
                    )
                })
            })
            .into_any_element(),
    )
}
