use kchess_contracts::calls;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;
use std::collections::HashMap;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::check::VoiceLimit;
use kchess_contracts::types::{VoiceAttempt, VoiceOutcome};
use kchess_ui::direction::h_flex;
use kchess_ui::notice::PushNotice as _;

use crate::core::AppCore;
use crate::theme::{Palette, radii};
use crate::widgets::{self, Look};
use kchess_ui::icon;
use kchess_ui::theme::font::TextRole as _;

const ENTRIES_READ: usize = 2000;
const SHOWN_AT_FIRST: usize = 40;
const SHOWN_PER_MORE: usize = 80;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Word {
    pub word: String,
    pub conf: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Entry {
    pub id: f64,
    pub at: f64,
    pub heard: String,
    pub confidence: f64,
    pub words: Vec<Word>,
    pub outcome: VoiceOutcome,
    pub parsed: Option<String>,
    pub expected: Option<String>,
    pub retry_of: Option<f64>,
}

impl From<VoiceAttempt> for Entry {
    fn from(attempt: VoiceAttempt) -> Entry {
        let input = attempt.input.into_inner();
        Entry {
            id: attempt.id as f64,
            at: attempt.at as f64,
            heard: input.heard,
            confidence: input.confidence,
            words: input
                .words
                .into_iter()
                .map(|word| Word {
                    word: word.word,
                    conf: word.conf,
                })
                .collect(),
            outcome: input.outcome,
            parsed: input.parsed,
            expected: input.expected,
            retry_of: input.retry_of.map(|id| id as f64),
        }
    }
}

fn succeeded(outcome: VoiceOutcome) -> bool {
    use VoiceOutcome::*;
    matches!(outcome, Played | Confirmed | Picked | Correct)
}

fn missed(outcome: VoiceOutcome) -> bool {
    use VoiceOutcome::*;
    matches!(outcome, Invalid | Unclear | Wrong | Cancelled | Replaced)
}

fn outcome_label(outcome: VoiceOutcome) -> kchess_ui::text::Message {
    match outcome {
        VoiceOutcome::Played => text::settings::PLAYED,
        VoiceOutcome::Pending => text::settings::WAITING_2,
        VoiceOutcome::Confirmed => text::settings::CONFIRMED,
        VoiceOutcome::Picked => text::settings::PICKED,
        VoiceOutcome::Cancelled => text::settings::CANCELLED,
        VoiceOutcome::Replaced => text::settings::SAID_AGAIN,
        VoiceOutcome::Abandoned => text::settings::MOVED_BY_HAND,
        VoiceOutcome::Invalid => text::settings::NO_MATCH,
        VoiceOutcome::Unclear => text::settings::UNCLEAR,
        VoiceOutcome::Command => text::settings::COMMAND,
        VoiceOutcome::Correct => text::settings::CORRECT,
        VoiceOutcome::Wrong => text::settings::WRONG_SQUARE,
    }
}

fn outcome_look(outcome: VoiceOutcome) -> Look {
    if succeeded(outcome) {
        Look::Success
    } else if matches!(
        outcome,
        VoiceOutcome::Unclear | VoiceOutcome::Cancelled | VoiceOutcome::Replaced
    ) {
        Look::Warning
    } else if missed(outcome) {
        Look::Error
    } else {
        Look::NeutralSoft
    }
}

fn tip_for(word: &str) -> Option<&'static str> {
    match word {
        "pawn" | "pond" => Some(text::settings::FOR_PAWN_MOVES_YOU_CAN_SKIP.as_str()),
        "b" | "c" | "d" | "e" | "g" => Some(text::settings::B_C_D_E_AND_G.as_str()),
        "to" | "two" => Some(text::settings::TO_AND_TWO_SOUND_THE_SAME.as_str()),
        _ => None,
    }
}

#[derive(Debug, PartialEq)]
pub(crate) struct Stats {
    pub phrases: usize,
    pub understood_percent: u32,
    pub repeats: usize,
    pub unclear: usize,
    pub noise: usize,
}

pub(crate) fn stats(entries: &[Entry]) -> Stats {
    let counted: Vec<&Entry> = entries
        .iter()
        .filter(|entry| succeeded(entry.outcome) || missed(entry.outcome))
        .collect();
    let success = counted
        .iter()
        .filter(|entry| succeeded(entry.outcome))
        .count();
    Stats {
        phrases: entries.len(),
        understood_percent: if counted.is_empty() {
            0
        } else {
            (success as f64 / counted.len() as f64 * 100.).round() as u32
        },
        repeats: entries
            .iter()
            .filter(|entry| entry.retry_of.is_some())
            .count(),
        unclear: entries
            .iter()
            .filter(|entry| entry.outcome == VoiceOutcome::Unclear)
            .count(),
        noise: entries
            .iter()
            .filter(|entry| entry.heard.contains("[unk]"))
            .count(),
    }
}

pub(crate) fn weak_words(entries: &[Entry]) -> Vec<(String, usize, f64)> {
    let mut by_word: HashMap<&str, (f64, usize)> = HashMap::new();
    for word in entries.iter().flat_map(|entry| &entry.words) {
        let item = by_word.entry(word.word.as_str()).or_default();
        item.0 += word.conf;
        item.1 += 1;
    }
    let mut words: Vec<(String, usize, f64)> = by_word
        .into_iter()
        .map(|(word, (sum, count))| (word.to_string(), count, sum / count as f64))
        .filter(|(_, count, conf)| *count >= 2 && *conf < 0.85)
        .collect();
    words.sort_by(|a, b| a.2.total_cmp(&b.2).then_with(|| a.0.cmp(&b.0)));
    words.truncate(10);
    words
}

pub(crate) fn mishearings(entries: &[Entry]) -> Vec<(String, String, usize)> {
    let mut groups: Vec<(String, String, usize)> = Vec::new();
    for entry in entries {
        let Some(meant) = &entry.expected else {
            continue;
        };
        if !missed(entry.outcome) {
            continue;
        }
        match groups
            .iter_mut()
            .find(|(heard, expected, _)| *heard == entry.heard && expected == meant)
        {
            Some(group) => group.2 += 1,
            None => groups.push((entry.heard.clone(), meant.clone(), 1)),
        }
    }
    groups.sort_by_key(|group| std::cmp::Reverse(group.2));
    groups.truncate(10);
    groups
}

fn confidence_percent(confidence: f64) -> String {
    widgets::format_percent(confidence * 100.)
}

fn when(at: f64) -> String {
    crate::dates::local_format(at, kchess_ui::locale::Form::DayTime)
}

pub(crate) struct VoiceHistory {
    entries: Vec<Entry>,
    loading: crate::loading::Loading,
    shown: usize,
}

impl VoiceHistory {
    pub(crate) fn new(cx: &mut Context<Self>) -> VoiceHistory {
        let mut history = VoiceHistory {
            entries: Vec::new(),
            loading: Default::default(),
            shown: SHOWN_AT_FIRST,
        };
        history.load(cx);
        history
    }

    pub(crate) fn load(&mut self, cx: &mut Context<Self>) {
        let read = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::VoiceHistory {
                limit: VoiceLimit::new(ENTRIES_READ as u32)?,
            })
        }));
        self.loading.load(
            cx,
            "voice-history",
            |this: &mut Self| &mut this.loading,
            read,
            |this, answer, _| {
                if let Ok(list) = answer {
                    this.entries = list.into_iter().map(Entry::from).collect();
                }
            },
        );
        cx.notify();
    }

    fn export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let document = cx
            .global::<AppCore>()
            .request(calls::VoiceHistoryDocument {});
        cx.spawn_in(window, async move |_, cx| {
            let outcome = match document.await {
                Err(cause) => Some(Err(kchess_ui_app::loading::failure(
                    "voice-history",
                    &cause,
                ))),
                Ok(text) => {
                    let name = format!("kchess-voice-history-{}.json", crate::dates::today_iso());
                    match cx.update(|_, cx| crate::export::save_text(&name, text, cx)) {
                        Ok(saving) => saving.await,
                        Err(_) => None,
                    }
                }
            };
            cx.update(|window, cx| match outcome {
                Some(Ok(path)) => window.push_notice(
                    crate::export::saved_notice(text::settings::SAVED_THE_VOICE_HISTORY, path),
                    cx,
                ),
                Some(Err(cause)) => kchess_ui_app::notifications::error(
                    Some(text::settings::THE_EXPORT_FAILED.as_str()),
                    cause,
                    window,
                    cx,
                ),
                None => {}
            })
            .ok();
        })
        .detach();
    }

    fn ask_clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        crate::widgets::confirm_danger(
            window,
            cx,
            text::settings::CLEAR_VOICE_HISTORY,
            text::settings::EVERY_LOGGED_PHRASE_IS_DELETED_EXPORT,
            text::settings::CLEAR,
            move |_, cx| {
                this.update(cx, |this, cx| this.clear(cx)).ok();
            },
        );
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        let clearing = cx.global::<AppCore>().request(calls::ClearVoiceHistory {});
        cx.spawn(async move |this, cx| {
            let cleared = clearing.await;
            this.update(cx, |this, cx| match cleared {
                Ok(_) => this.load(cx),
                Err(cause) => {
                    this.loading.failed("voice-history", &cause);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}

fn subtitle(text: &'static str, palette: &Palette) -> Div {
    div()
        .text_size(font::BODY)
        .font_weight(FontWeight::MEDIUM)
        .text_color(palette.highlighted)
        .child(text)
}

impl VoiceHistory {
    fn history_header(&self, empty: bool, palette: &Palette, cx: &Context<Self>) -> Div {
        h_flex()
            .justify_between()
            .gap(space::M)
            .child(widgets::heading(text::settings::VOICE_HISTORY, palette))
            .child(
                h_flex()
                    .gap(space::S)
                    .child(
                        Button::new("voice-history-refresh")
                            .ghost()
                            .icon(icon("rotate-cw"))
                            .loading(self.loading.busy())
                            .accessibility_label(text::settings::REFRESH)
                            .on_click(cx.listener(|this, _, _, cx| this.load(cx))),
                    )
                    .child(
                        Button::new("voice-history-export")
                            .outline()
                            .icon(icon("download"))
                            .label(text::settings::EXPORT_JSON)
                            .disabled(empty)
                            .on_click(cx.listener(|this, _, window, cx| this.export(window, cx))),
                    )
                    .child(
                        Button::new("voice-history-clear")
                            .ghost()
                            .danger()
                            .icon(icon("trash-2"))
                            .label(text::settings::CLEAR)
                            .disabled(empty)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.ask_clear(window, cx)),
                            ),
                    ),
            )
    }
}

fn stat_tile(value: String, label: &'static str, palette: &Palette) -> Div {
    v_flex()
        .flex_1()
        .min_w(px(110.))
        .px(space::M)
        .py(space::S)
        .rounded(radii::BOX)
        .bg(palette.elevated)
        .child(div().text_heading().child(value))
        .child(widgets::caption(label, palette))
}

pub(crate) fn figures(stats: &Stats) -> [(String, text::Message); 5] {
    [
        (stats.phrases.to_string(), text::settings::PHRASES_HEARD),
        (
            format!("{}%", stats.understood_percent),
            text::settings::PHRASES_UNDERSTOOD,
        ),
        (stats.repeats.to_string(), text::settings::HAD_TO_REPEAT),
        (stats.unclear.to_string(), text::settings::TOO_UNCLEAR),
        (stats.noise.to_string(), text::settings::WITH_UNKNOWN_SOUNDS),
    ]
}

fn stat_tiles(entries: &[Entry], palette: &Palette) -> Div {
    h_flex().flex_wrap().gap(space::S).children(
        figures(&stats(entries)).map(|(value, label)| stat_tile(value, label.as_str(), palette)),
    )
}

fn weak_words_column(entries: &[Entry], palette: &Palette) -> Div {
    let weak = weak_words(entries);
    v_flex()
        .flex_1()
        .min_w(px(260.))
        .gap(space::S)
        .child(subtitle(
            text::settings::LEAST_CERTAIN_WORDS.as_str(),
            palette,
        ))
        .when(weak.is_empty(), |column| {
            column.child(widgets::caption(
                text::settings::NO_WORD_STANDS_OUT_YET,
                palette,
            ))
        })
        .children(weak.into_iter().map(|(word, count, conf)| {
            v_flex()
                .gap(space::XXS)
                .child(
                    h_flex()
                        .gap(space::S)
                        .text_size(font::BODY)
                        .child(
                            div()
                                .w(px(70.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(word.clone()),
                        )
                        .child(
                            div()
                                .w(px(100.))
                                .h(px(6.))
                                .rounded_full()
                                .bg(palette.accented)
                                .child(
                                    div()
                                        .h_full()
                                        .rounded_full()
                                        .bg(if conf < 0.6 {
                                            palette.error
                                        } else {
                                            palette.primary
                                        })
                                        .w(relative(conf as f32)),
                                ),
                        )
                        .child(widgets::caption(
                            format!("{} · {count}×", confidence_percent(conf)),
                            palette,
                        )),
                )
                .children(tip_for(&word).map(|tip| widgets::caption(tip, palette)))
        }))
}

fn heard_meant_column(entries: &[Entry], palette: &Palette) -> Div {
    let pairs = mishearings(entries);
    v_flex()
        .flex_1()
        .min_w(px(260.))
        .gap(space::S)
        .child(subtitle(text::settings::HEARD_MEANT.as_str(), palette))
        .when(pairs.is_empty(), |column| {
            column.child(widgets::caption(
                text::settings::NO_CORRECTIONS_YET,
                palette,
            ))
        })
        .children(pairs.into_iter().map(|(heard, meant, count)| {
            h_flex()
                .gap(space::S)
                .text_size(font::BODY)
                .child(
                    div()
                        .text_color(palette.text_muted)
                        .child(format!("“{heard}”")),
                )
                .child(
                    icon("arrow-right")
                        .size(icon_size::SMALL)
                        .text_color(palette.text_muted),
                )
                .child(div().font_weight(FontWeight::MEDIUM).child(meant))
                .when(count > 1, |row| {
                    row.child(widgets::caption(format!("{count}×"), palette))
                })
        }))
}

fn head(text: &'static str, palette: &Palette) -> AnyElement {
    widgets::caption(text, palette).into_any_element()
}

fn column(width: f32) -> Div {
    div().w(px(width)).flex_shrink_0().min_w_0()
}

fn history_row(cells: [AnyElement; 5], palette: &Palette) -> Div {
    let [at, heard, parsed, meant, result] = cells;
    h_flex()
        .gap(space::M)
        .py(space::S_NUDGE)
        .border_b_1()
        .border_color(palette.border)
        .text_size(font::BODY)
        .child(column(120.).child(at))
        .child(div().flex_1().min_w_0().child(heard))
        .child(column(110.).child(parsed))
        .child(column(70.).child(meant))
        .child(column(110.).child(result))
}

fn entry_row(entry: &Entry, palette: &Palette) -> Div {
    let words: Vec<AnyElement> = if entry.words.is_empty() {
        vec![div().child(entry.heard.clone()).into_any_element()]
    } else {
        entry
            .words
            .iter()
            .map(|word| {
                div()
                    .when(word.conf < 0.6, |word| {
                        word.text_color(palette.error).underline()
                    })
                    .child(word.word.clone())
                    .into_any_element()
            })
            .collect()
    };
    history_row(
        [
            widgets::caption(when(entry.at), palette).into_any_element(),
            h_flex()
                .gap(space::XS)
                .flex_wrap()
                .when(entry.retry_of.is_some(), |cell| {
                    cell.child(
                        icon("repeat")
                            .size(icon_size::SMALL)
                            .text_color(palette.text_muted),
                    )
                })
                .children(words)
                .child(widgets::caption(
                    confidence_percent(entry.confidence),
                    palette,
                ))
                .into_any_element(),
            div()
                .child(
                    entry
                        .parsed
                        .as_deref()
                        .map_or("—".to_string(), |parsed| parsed.replace('|', " / ")),
                )
                .into_any_element(),
            div()
                .child(entry.expected.clone().unwrap_or_else(|| "—".into()))
                .into_any_element(),
            h_flex()
                .child(widgets::badge(
                    outcome_label(entry.outcome),
                    outcome_look(entry.outcome),
                    palette,
                ))
                .into_any_element(),
        ],
        palette,
    )
}

impl Render for VoiceHistory {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let empty = self.entries.is_empty();
        let header = self.history_header(empty, &palette, cx);
        let mut card = widgets::card(&palette).gap(space::L).child(header);
        if let Some(error) = self.loading.error() {
            return card.child(
                div()
                    .text_size(font::BODY)
                    .text_color(palette.error)
                    .child(error.clone()),
            );
        }
        if empty {
            if !self.loading.busy() {
                card = card.child(widgets::caption(
                    text::settings::NOTHING_YET_SPEAK_A_FEW_MOVES,
                    &palette,
                ));
            }
            return card;
        }
        let tiles = stat_tiles(&self.entries, &palette);
        let words = weak_words_column(&self.entries, &palette);
        let heard_meant = heard_meant_column(&self.entries, &palette);
        let recent = self
            .entries
            .iter()
            .take(self.shown)
            .map(|entry| entry_row(entry, &palette));
        card.child(tiles)
            .child(
                h_flex()
                    .flex_wrap()
                    .items_start()
                    .gap(space::XXXL)
                    .child(words)
                    .child(heard_meant),
            )
            .child(subtitle(text::settings::RECENT.as_str(), &palette))
            .child(
                v_flex()
                    .child(history_row(
                        [
                            head(text::settings::WHEN.as_str(), &palette),
                            head(text::settings::HEARD.as_str(), &palette),
                            head(text::settings::READ_AS.as_str(), &palette),
                            head(text::settings::MEANT.as_str(), &palette),
                            head(text::settings::RESULT.as_str(), &palette),
                        ],
                        &palette,
                    ))
                    .children(recent),
            )
            .when(self.entries.len() > self.shown, |card| {
                card.child(
                    h_flex().child(
                        widgets::text_button("voice-history-more")
                            .label(text::settings::SHOW_MORE)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.shown += SHOWN_PER_MORE;
                                cx.notify();
                            })),
                    ),
                )
            })
    }
}
