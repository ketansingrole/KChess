use std::time::Duration;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::component::{IndexPath, Sizable as _, WindowExt as _, v_flex};
use gpui_kit::*;
use kchess_contracts::Level;
use kchess_contracts::types::{AnalysisReason, AnalysisRequestFields, AnalysisUpdate};
use kchess_domain::trainer::analysis_tree::Score;
use kchess_domain::trainer::deep::{Candidate, DeepSearch, Reach};
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::direction::h_flex;
use kchess_ui::notice::{Notice, PushNotice as _};
use kchess_ui::theme::font;
use kchess_ui::{icon, space, text};
use shakmaty::Position as _;

use super::AnalysisPage;
use super::position::position_of;
use crate::game::tree::moves_of;
use crate::position_engine::EngineLook;
use crate::theme::Palette;
use crate::widgets::{self, Choice};

const SECONDS: [u32; 5] = [5, 15, 30, 60, 300];
const WIDTHS: [usize; 4] = [1, 2, 3, 4];
const LENGTHS: [usize; 5] = [2, 4, 6, 8, 12];
const USUAL: (usize, usize, usize) = (1, 1, 2);
const TRY_AGAIN_AFTER: Duration = Duration::from_secs(3);
const ONE_UNDO_STEP: &str = "deep-analysis";

pub(super) struct Deep {
    search: DeepSearch,
    seconds: u32,
    asked: Option<String>,
    look: EngineLook,
    again: Option<Task<()>>,
    navigation: u64,
}

impl Deep {
    fn time_left(&self) -> String {
        time_said(self.search.left() as u64 * u64::from(self.seconds))
    }
}

fn time_said(seconds: u64) -> String {
    let minutes = seconds.div_ceil(60);
    if seconds < 60 {
        text::analysis::seconds_each(seconds)
    } else if minutes < 60 {
        text::analysis::minutes_long(minutes)
    } else {
        text::analysis::hours_long(minutes / 60, minutes % 60)
    }
}

fn candidates(update: &AnalysisUpdate) -> Vec<Candidate> {
    update
        .lines
        .iter()
        .filter_map(|line| {
            Some(Candidate {
                uci: line.pv.first()?.clone(),
                score: Score {
                    cp: line.cp,
                    mate: line.mate,
                },
                depth: line.depth,
            })
        })
        .collect()
}

impl AnalysisPage {
    pub(super) fn can_analyse_deeply(&self, cx: &App) -> bool {
        Self::assistance_allowed(cx)
            && self.analysis_ready()
            && self.deep.is_none()
            && self.quiz.is_none()
            && self.practice.is_none()
            && self.computer.is_none()
    }

    pub(super) fn open_deep_analysis(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = cx.entity().downgrade();
        let dialog = cx.new(|cx| DeepDialog::new(page, window, cx));
        widgets::open_dialog(window, cx, move |modal, _, _| {
            let submit = dialog.clone();
            modal
                .title(text::analysis::DEEP_ANALYSIS)
                .w(DialogSize::Small)
                .child(dialog.clone())
                .on_ok(move |_, window, cx| {
                    submit.update(cx, |dialog, cx| dialog.start(window, cx));
                    false
                })
        });
    }

    pub(super) fn start_deep_analysis(
        &mut self,
        reach: Reach,
        seconds: u32,
        cx: &mut Context<Self>,
    ) {
        if !self.can_analyse_deeply(cx) {
            return;
        }
        self.threat = false;
        self.search.stop(false, cx);
        self.deep = Some(Deep {
            search: DeepSearch::new(&self.path, reach),
            seconds,
            asked: None,
            look: EngineLook::default(),
            again: None,
            navigation: self.navigation,
        });
        self.changed(cx);
    }

    fn may_search_deeply(&self, cx: &App) -> bool {
        self.attached
            && Self::assistance_allowed(cx)
            && self.analysis_ready()
            && self.reviewing(cx).is_none()
            && !self.hides_engine()
    }

    pub(super) fn follow_deep_analysis(&mut self, cx: &mut Context<Self>) {
        let Some(deep) = &self.deep else { return };
        if deep.navigation != self.navigation {
            self.deep = None;
            self.deep_engine.stop(false, cx);
            self.analyse(cx);
            return;
        }
        if !self.may_search_deeply(cx) {
            self.pause_deep_analysis(cx);
            return;
        }
        while let Some(request) = self.next_deep_request() {
            let Some(deep) = &mut self.deep else { return };
            let path = deep.search.next().map(|step| step.path.clone());
            let Some(request) = request else {
                deep.search.answered(&mut self.root, &[]);
                continue;
            };
            if deep.asked != path {
                deep.asked = path;
                let long = Duration::from_secs(u64::from(deep.seconds));
                deep.look.start(long, Self::deep_look_ended, cx);
                self.deep_engine.search_unless_running(
                    Some(request),
                    |page: &mut Self| &mut page.deep_engine,
                    cx,
                );
            }
            cx.notify();
            return;
        }
        self.finish_deep_analysis(None, cx);
    }

    fn next_deep_request(&self) -> Option<Option<AnalysisRequestFields>> {
        let deep = self.deep.as_ref()?;
        let step = deep.search.next()?;
        if self.root.existing_path(&step.path) != step.path {
            return Some(None);
        }
        let node = self.root.node_at(&step.path);
        let legal = position_of(self.root.variant(), &node.fen)
            .filter(|position| !position.is_game_over())
            .map_or(0, |position| position.legal_moves().len());
        Some((legal > 0).then(|| AnalysisRequestFields {
            fen: node.fen.clone(),
            lines: u32::try_from(deep.search.lines().min(legal)).unwrap_or(1),
            infinite: Some(true),
            root_fen: Some(self.root.fen.clone()),
            moves: Some(moves_of(&step.path)),
            client_id: None,
            variant: self.fairy_variant(),
            lichess_engine: self.engine.remote().cloned(),
            beside: None,
        }))
    }

    fn pause_deep_analysis(&mut self, cx: &mut Context<Self>) {
        let Some(deep) = &mut self.deep else { return };
        deep.look.clear();
        deep.again = None;
        if deep.asked.take().is_some() {
            self.deep_engine.stop(false, cx);
        }
        cx.notify();
    }

    pub(super) fn deep_reported(&mut self, update: &AnalysisUpdate, cx: &mut Context<Self>) {
        let Some(deep) = &mut self.deep else { return };
        if !self.deep_engine.receive(update) {
            return;
        }
        match update.reason {
            None => deep.look.reported(Self::deep_look_ended, cx),
            Some(AnalysisReason::Completed) => self.deep_look_ended(cx),
            Some(AnalysisReason::Interrupted) => {
                self.pause_deep_analysis(cx);
                if let Some(deep) = &mut self.deep {
                    deep.again = Some(kchess_ui_app::timer::after(
                        TRY_AGAIN_AFTER,
                        cx,
                        Self::follow_deep_analysis,
                    ));
                }
            }
            Some(AnalysisReason::Failed) => {
                let error = update.error.as_ref().map(text::said).unwrap_or_default();
                crate::log::write(Level::Warn, "analysis", &format!("deep analysis: {error}"));
                self.finish_deep_analysis(Some(error), cx);
            }
        }
        cx.notify();
    }

    fn deep_look_ended(&mut self, cx: &mut Context<Self>) {
        if let Some(error) = &self.deep_engine.error {
            let error = text::said(error);
            self.finish_deep_analysis(Some(error), cx);
            return;
        }
        let Some(found) = self.deep_engine.update.as_ref().map(candidates) else {
            self.pause_deep_analysis(cx);
            self.follow_deep_analysis(cx);
            return;
        };
        let Some(deep) = &mut self.deep else { return };
        deep.look.clear();
        deep.asked = None;
        deep.search.answered(&mut self.root, &found);
        self.typing_comment = Some(ONE_UNDO_STEP.to_string());
        self.changed(cx);
    }

    pub(super) fn finish_deep_analysis(&mut self, error: Option<String>, cx: &mut Context<Self>) {
        let Some(mut deep) = self.deep.take() else {
            return;
        };
        let complete = deep.search.next().is_none();
        self.deep_engine.stop(false, cx);
        deep.search.finish(&mut self.root);
        self.typing_comment = Some(ONE_UNDO_STEP.to_string());
        self.changed(cx);
        let title = if complete {
            text::analysis::DEEP_ANALYSIS_FINISHED
        } else {
            text::analysis::DEEP_ANALYSIS_STOPPED
        };
        let found = error.unwrap_or_else(|| {
            text::analysis::deep_analysis_found(deep.search.searched(), deep.search.added())
        });
        kchess_ui::with_window(cx, move |_: &mut Self, window, cx| {
            window.push_notice(Notice::new().title(title).message(found), cx);
        });
    }

    pub(super) fn render_deep_analysis(
        &self,
        deep: &Deep,
        cx: &Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let searched = deep.search.searched();
        let share = searched as f32 / (searched + deep.search.left()).max(1) as f32;
        let running = deep.asked.is_some();
        let status = if running {
            text::analysis::deep_analysis_progress(searched, deep.time_left())
        } else {
            text::analysis::DEEP_ANALYSIS_PAUSED.to_string()
        };
        v_flex()
            .flex_none()
            .gap(space::S)
            .child(
                h_flex()
                    .gap(space::S)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(font::SMALL)
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(text::analysis::DEEP_ANALYSIS),
                            )
                            .child(
                                div()
                                    .id("deep-analysis-status")
                                    .test_support()
                                    .aria_label(status.clone())
                                    .text_size(font::CAPTION)
                                    .text_color(palette.text_muted)
                                    .font_features(widgets::tabular())
                                    .child(status),
                            ),
                    )
                    .child(
                        Button::new("deep-analysis-stop")
                            .ghost()
                            .small()
                            .size(kchess_ui::widgets::ICON_TARGET)
                            .icon(icon("x"))
                            .tooltip(text::analysis::STOP_DEEP_ANALYSIS)
                            .accessibility_label(text::analysis::STOP_DEEP_ANALYSIS)
                            .on_click(
                                cx.listener(|this, _, _, cx| this.finish_deep_analysis(None, cx)),
                            ),
                    ),
            )
            .child(widgets::progress_bar(
                "deep-analysis-progress",
                Some(share),
                palette,
            ))
            .into_any_element()
    }
}

type Pick = Entity<SelectState<Vec<Choice>>>;

struct DeepDialog {
    page: WeakEntity<AnalysisPage>,
    seconds: Pick,
    width: Pick,
    length: Pick,
    _subscriptions: [Subscription; 3],
}

fn picked<T: Copy>(pick: &Pick, of: &[T], usual: usize, cx: &App) -> T {
    let row = pick.read(cx).selected_index(cx).map(|index| index.row);
    of[row.filter(|row| *row < of.len()).unwrap_or(usual)]
}

impl DeepDialog {
    fn new(page: WeakEntity<AnalysisPage>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut pick = |labels: Vec<String>, usual: usize| {
            let choices: Vec<Choice> = labels
                .into_iter()
                .enumerate()
                .map(|(index, label)| Choice::new(index.to_string(), label))
                .collect();
            cx.new(|cx| SelectState::new(choices, Some(IndexPath::new(usual)), window, cx))
        };
        let seconds = pick(
            SECONDS
                .iter()
                .map(|seconds| time_said(u64::from(*seconds)))
                .collect(),
            USUAL.0,
        );
        let width = pick(WIDTHS.iter().map(ToString::to_string).collect(), USUAL.1);
        let length = pick(
            LENGTHS
                .iter()
                .map(|plies| text::analysis::half_moves(*plies))
                .collect(),
            USUAL.2,
        );
        let redraw = |pick: &Pick, cx: &mut Context<Self>| cx.observe(pick, |_, _, cx| cx.notify());
        DeepDialog {
            page,
            _subscriptions: [
                redraw(&seconds, cx),
                redraw(&width, cx),
                redraw(&length, cx),
            ],
            seconds,
            width,
            length,
        }
    }

    fn chosen(&self, cx: &App) -> (Reach, u32) {
        let reach = Reach {
            width: picked(&self.width, &WIDTHS, USUAL.1, cx),
            plies: picked(&self.length, &LENGTHS, USUAL.2, cx),
        };
        (reach, picked(&self.seconds, &SECONDS, USUAL.0, cx))
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (reach, seconds) = self.chosen(cx);
        window.close_dialog(cx);
        self.page
            .update(cx, |page, cx| page.start_deep_analysis(reach, seconds, cx))
            .ok();
    }
}

impl Render for DeepDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let (reach, seconds) = self.chosen(cx);
        let positions = reach.most_positions();
        let estimate = text::analysis::at_most_positions(
            positions,
            time_said(positions as u64 * u64::from(seconds)),
        );
        let row = |label: text::Message, pick: &Pick| {
            crate::widgets::setting_row(
                div().flex_1().child(label),
                div()
                    .w(px(140.))
                    .child(Select::new(pick).small().accessibility_label(label)),
            )
        };
        v_flex()
            .gap(space::M)
            .child(row(text::analysis::TIME_PER_POSITION, &self.seconds))
            .child(row(text::analysis::MOVES_TO_COMPARE, &self.width))
            .child(row(text::analysis::LENGTH_OF_THE_LINES, &self.length))
            .child(
                widgets::caption(estimate.clone(), &palette)
                    .id("deep-analysis-estimate")
                    .test_support()
                    .aria_label(estimate),
            )
            .child(widgets::dialog_footer(
                None,
                None,
                [
                    Button::new("deep-analysis-cancel")
                        .ghost()
                        .label(text::CANCEL)
                        .on_click(|_, window, cx| window.close_dialog(cx))
                        .into_any_element(),
                    Button::new("deep-analysis-start")
                        .primary()
                        .label(text::analysis::START_DEEP_ANALYSIS)
                        .on_click(cx.listener(|this, _, window, cx| this.start(window, cx)))
                        .into_any_element(),
                ],
                &palette,
            ))
    }
}
