use gpui_kit::component::Disableable as _;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::dialog::AlertDialog;
use gpui_kit::component::{Sizable as _, v_flex};
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::AiModelName;
use kchess_contracts::types::{
    AiConnection, AiEffort, AiExplanation, AiModelList, AiProblem, AiRequest, AiRequestFields,
};
use kchess_ui::direction::h_flex;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui_app::log::ResultExt as _;
use shakmaty::Color;

use crate::core::AppCore;
use crate::theme::{Palette, radii};
use kchess_ui::icon;

pub const USAGE_SETTINGS: &str = "https://chatgpt.com/#settings";

pub const SENT_TO_OPENAI: kchess_ui::text::Message = text::board::WHEN_YOU_ASK_FOR_AN_EXPLANATION;

pub struct Ai {
    pub status: AiConnection,
    pub models: Vec<(String, String)>,
    pub busy: bool,
    reads: crate::loading::Epoch,
    writes: crate::loading::Epoch,
    model_reads: crate::loading::Epoch,
}

#[derive(Clone)]
pub(crate) struct AiHandle(pub Entity<Ai>);

impl Global for AiHandle {}

pub fn init(cx: &mut App) {
    let ai = cx.new(|_| Ai {
        status: AiConnection::default(),
        models: Vec::new(),
        busy: false,
        reads: crate::loading::Epoch::default(),
        writes: crate::loading::Epoch::default(),
        model_reads: crate::loading::Epoch::default(),
    });
    cx.set_global(AiHandle(ai.clone()));
    ai.update(cx, |ai, cx| ai.refresh(cx));
}

pub fn handle(cx: &App) -> Entity<Ai> {
    cx.global::<AiHandle>().0.clone()
}

impl Ai {
    pub fn connected(&self) -> bool {
        self.status.connected
    }

    fn adopt(&mut self, status: AiConnection, cx: &mut Context<Self>) {
        let connected = status.connected;
        self.status = status;
        if connected {
            self.load_models(cx);
        } else {
            self.model_reads.invalidate();
            self.models.clear();
        }
        cx.notify();
    }

    fn adopt_status(&mut self, status: AiConnection, cx: &mut Context<Self>) {
        if status.connected == self.status.connected {
            self.status = status;
            cx.notify();
        } else {
            self.adopt(status, cx);
        }
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.read_status(Self::adopt, cx);
    }

    fn refresh_status(&mut self, cx: &mut Context<Self>) {
        self.read_status(Self::adopt_status, cx);
    }

    fn read_status(
        &mut self,
        adopt: fn(&mut Self, AiConnection, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) {
        let turn = self.reads.start();
        let read = cx.global::<AppCore>().lookup(calls::AiStatus {});
        let task = cx.spawn(async move |this, cx| {
            let Some(status) = read.await.warn_on_err() else {
                return;
            };
            this.update(cx, |this, cx| {
                if this.reads.is_current(turn) {
                    adopt(this, status, cx);
                }
            })
            .ok();
        });
        self.reads.hold(task);
    }

    fn load_models(&mut self, cx: &mut Context<Self>) {
        let turn = self.model_reads.start();
        let read = cx.global::<AppCore>().lookup(calls::AiModels {});
        let task = cx.spawn(async move |this, cx| {
            let Some(answer) = read.await.warn_on_err() else {
                return;
            };
            let models = match answer {
                AiModelList::Listed { models } => models,
                AiModelList::Refused { .. } => Vec::new(),
            };
            this.update(cx, |this, cx| {
                if !this.model_reads.is_current(turn) {
                    return;
                }
                this.models = models
                    .into_iter()
                    .map(|model| (model.slug, model.name))
                    .collect();
                cx.notify();
            })
            .ok();
        });
        self.model_reads.hold(task);
    }

    pub fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let first = !self.status.registered;
        let turn = self.writes.start();
        let connected = cx.global::<AppCore>().request(calls::AiConnect {});
        cx.spawn_in(window, async move |this, cx| {
            let result = connected.await;
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                cx.notify();
                match result {
                    Ok(status) => {
                        if this.writes.is_current(turn) {
                            this.reads.invalidate();
                            this.adopt(status, cx);
                        }
                        if first {
                            welcome(window, cx);
                        }
                    }
                    Err(cause) => {
                        window.push_notice(kchess_ui_app::loading::failure("ai", &cause), cx)
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn disconnect(&mut self, cx: &mut Context<Self>) {
        let turn = self.writes.start();
        let done = cx.global::<AppCore>().request(calls::AiDisconnect {});
        cx.spawn(async move |this, cx| {
            let Some(status) = done.await.warn_on_err() else {
                return;
            };
            this.update(cx, |this, cx| {
                if this.writes.is_current(turn) {
                    this.reads.invalidate();
                    this.adopt(status, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn choose(&mut self, model: Option<String>, effort: AiEffort, cx: &mut Context<Self>) {
        let turn = self.writes.start();
        let call = model
            .map(AiModelName::new)
            .transpose()
            .map(|model| calls::AiSetOptions { model, effort });
        let saved = cx.global::<AppCore>().request(call);
        cx.spawn(async move |this, cx| {
            let Some(status) = saved.await.warn_on_err() else {
                return;
            };
            this.update(cx, |this, cx| {
                if this.writes.is_current(turn) {
                    this.reads.invalidate();
                    this.status = status;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}

fn welcome(window: &mut Window, cx: &mut App) {
    crate::widgets::open_alert_dialog(window, cx, |dialog: AlertDialog, _, _| {
        dialog
            .title(text::board::USING_YOUR_CHATGPT_PLAN)
            .description(text::board::EXPLANATIONS_YOU_ASK_FOR_USE_YOUR)
            .ok_text(text::board::GOT_IT)
            .ok_variant(ButtonVariant::Primary)
    });
}

pub type OnAnswer = std::rc::Rc<dyn Fn(&mut App)>;

#[derive(Clone, PartialEq)]
enum Phase {
    Asking,
    Said(SharedString),
    Refused(AiProblem),
    Failed(String),
}

#[derive(Default)]
pub struct Explainer {
    request: Option<AiRequestFields>,
    phase: Option<Phase>,
    asked: kchess_ui_app::loading::Epoch,
}

impl Explainer {
    pub(crate) fn ask(
        &mut self,
        request: AiRequestFields,
        on_answer: Option<OnAnswer>,
        cx: &mut Context<Self>,
    ) {
        let asked = self.asked.start();
        self.request = Some(request.clone());
        self.phase = Some(Phase::Asking);
        cx.notify();
        let answer = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::AiExplain {
                request: AiRequest::new(request)?,
            })
        }));
        let task = cx.spawn(async move |this, cx| {
            let result = answer.await;
            this.update(cx, |this, cx| {
                if !this.asked.is_current(asked) {
                    return;
                }
                this.phase = Some(match result {
                    Ok(AiExplanation::Told { text }) => {
                        if let Some(on_answer) = &on_answer {
                            on_answer(cx);
                        }
                        Phase::Said(text.into())
                    }
                    Ok(AiExplanation::Refused { problem }) => Phase::Refused(problem),
                    Err(cause) => Phase::Failed(kchess_ui_app::loading::failure("ai", &cause)),
                });
                cx.notify();
                handle(cx).update(cx, |ai, cx| ai.refresh_status(cx));
            })
            .ok();
        });
        self.asked.hold(task);
    }
}

fn refusal_text(problem: AiProblem) -> &'static str {
    match problem {
        AiProblem::Connect => text::board::SIGN_IN_TO_CHATGPT_AGAIN.as_str(),
        AiProblem::Limit => text::board::CHATGPT_USAGE_LIMIT_REACHED.as_str(),
        AiProblem::Ineligible => text::board::THIS_CHATGPT_PLAN_CANT_BE_USED.as_str(),
        AiProblem::Unsupported => text::board::THIS_MODEL_CANT_ANSWER_HERE.as_str(),
        AiProblem::Unverified => text::board::NO_RELIABLE_EXPLANATION_FOR_THIS_ONE.as_str(),
        AiProblem::Unavailable => text::board::CHATGPT_IS_UNAVAILABLE.as_str(),
    }
}

fn manage_usage(id: &'static str) -> Button {
    Button::new(id)
        .ghost()
        .small()
        .label(text::board::MANAGE_USAGE)
        .on_click(|_, _, cx| cx.open_url(USAGE_SETTINGS))
}

fn given_lines(request: &AiRequestFields) -> Vec<Vec<String>> {
    let played = request
        .played
        .iter()
        .chain(&request.refutation)
        .cloned()
        .collect();
    vec![request.best.clone(), request.moves.clone(), played]
}

fn said(
    text: &str,
    request: &AiRequestFields,
    orientation: Color,
    palette: &Palette,
) -> AnyElement {
    let named = kchess_domain::coach::named_moves(text, &request.fen, &given_lines(request));
    if named.is_empty() {
        return div().child(text.to_string()).into_any_element();
    }
    let variant = kchess_domain::variant::Variant::Standard;
    let mut named = named.into_iter().enumerate().peekable();
    let mut words: Vec<AnyElement> = Vec::new();
    let mut at = 0;
    for word in text.split_inclusive(char::is_whitespace) {
        let end = at + word.len();
        let mut parts: Vec<AnyElement> = Vec::new();
        let mut from = at;
        while let Some((index, move_named)) = named.next_if(|(_, named)| named.range.end <= end) {
            let range = move_named.range.clone();
            if range.start > from {
                parts.push(text[from..range.start].to_string().into_any_element());
            }
            parts.push(
                div()
                    .id(("ai-move", index))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.toned)
                    .tooltip(crate::board::preview_tip(
                        move_named.fen,
                        move_named.uci,
                        variant,
                        orientation,
                    ))
                    .child(text[range.clone()].to_string())
                    .into_any_element(),
            );
            from = range.end;
        }
        if from < end {
            parts.push(text[from..end].to_string().into_any_element());
        }
        words.push(h_flex().flex_none().children(parts).into_any_element());
        at = end;
    }
    h_flex()
        .flex_wrap()
        .items_baseline()
        .children(words)
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
pub fn explain_block(
    id: &'static str,
    label: &'static str,
    explainer: &Entity<Explainer>,
    request: AiRequestFields,
    orientation: Color,
    on_answer: Option<OnAnswer>,
    cx: &App,
    palette: &Palette,
) -> Option<AnyElement> {
    let ai = handle(cx);
    let state = explainer.read(cx);
    let phase = state
        .phase
        .clone()
        .filter(|_| state.request.as_ref() == Some(&request));
    if !ai.read(cx).connected() && phase.is_none() {
        return None;
    }
    let ask = {
        let explainer = explainer.clone();
        let request = request.clone();
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            explainer.update(cx, |explainer, cx| {
                explainer.ask(request.clone(), on_answer.clone(), cx);
            });
        }
    };
    let button = |text: &'static str| {
        Button::new(SharedString::from(format!("{id}-explain")))
            .outline()
            .w_full()
            .icon(icon("lightbulb"))
            .label(text)
    };
    let muted = palette.text_muted;
    let panel = |content: AnyElement| {
        v_flex()
            .gap(space::S_NUDGE)
            .p(space::M_NUDGE)
            .rounded(radii::BOX)
            .bg(palette.accented)
            .text_size(font::BODY)
            .child(content)
    };
    Some(match phase {
        None => button(label).on_click(ask).into_any_element(),
        Some(Phase::Asking) => button(text::board::EXPLAINING.as_str())
            .disabled(true)
            .into_any_element(),
        Some(Phase::Said(text)) => panel(said(&text, &request, orientation, palette))
            .child(
                h_flex()
                    .gap(space::S)
                    .justify_between()
                    .text_size(font::SMALL)
                    .text_color(muted)
                    .child(text::board::USING_CHATGPT_PLAN)
                    .child(manage_usage("ai-manage-usage")),
            )
            .into_any_element(),
        Some(Phase::Refused(problem)) => {
            let action = match problem {
                AiProblem::Connect => Some(
                    Button::new("ai-connect-again")
                        .outline()
                        .small()
                        .label(text::board::CONTINUE_WITH_CHATGPT)
                        .on_click(move |_, window, cx| {
                            ai.update(cx, |ai, cx| ai.connect(window, cx));
                        })
                        .into_any_element(),
                ),
                AiProblem::Limit => Some(manage_usage("ai-limit-usage").into_any_element()),
                AiProblem::Unavailable => {
                    return Some(
                        panel(
                            crate::widgets::retry_line(
                                "ai-retry",
                                refusal_text(problem),
                                palette.text,
                                ask,
                            )
                            .into_any_element(),
                        )
                        .into_any_element(),
                    );
                }
                _ => None,
            };
            panel(div().child(refusal_text(problem)).into_any_element())
                .children(action)
                .into_any_element()
        }
        Some(Phase::Failed(message)) => {
            panel(div().child(message).into_any_element()).into_any_element()
        }
    })
}
