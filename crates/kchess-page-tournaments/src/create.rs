use futures::FutureExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::select::Select;
use gpui_kit::component::{Disableable as _, WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::CoreError;
use kchess_contracts::Variant;
use kchess_contracts::calls;
use kchess_contracts::check::{TournamentId, Username};
use kchess_contracts::types::{NewArena, NewArenaFields, TournamentDetail, TournamentStatus};
use kchess_domain::misc::constants::{
    ARENA_CLOCK_MINUTES, ARENA_DURATIONS, ARENA_INCREMENTS, ARENA_WAIT_MINUTES,
};
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;

use super::TournamentsPage;
use super::form::{self, Choices};
use kchess_ui::icon;
use kchess_ui::theme::{Palette, radii};
use kchess_ui_app::core::AppCore;
use kchess_ui_board::widgets::{self, Choice};

pub(super) fn clocks() -> impl Iterator<Item = f64> {
    ARENA_CLOCK_MINUTES
        .iter()
        .copied()
        .filter(|minutes| *minutes > 0.)
}

const LATER: &str = "later";

fn minutes_label(minutes: f64) -> String {
    text::tournaments::min(kchess_ui_board::widgets::clock_minutes(minutes))
}

fn duration_label(minutes: f64) -> String {
    if minutes < 60. || minutes % 60. != 0. {
        text::tournaments::min(&minutes)
    } else {
        format!("{} h", minutes / 60.)
    }
}

fn key(value: f64) -> String {
    value.to_string()
}

pub(super) fn next_round_hour(now: &jiff::ZonedDateTime) -> String {
    let up = jiff::ZonedDateTimeRound::new()
        .smallest(jiff::Unit::Hour)
        .mode(jiff::RoundMode::Ceil);
    now.checked_add(jiff::Span::new().hours(1))
        .and_then(|next| next.round(up))
        .map(|next| kchess_ui::dates::start_field(next.timestamp().as_millisecond() as f64))
        .unwrap_or_default()
}

struct Editing {
    id: String,
    started: bool,
    starts_at: i64,
}

fn given_name(full: &str) -> &str {
    full.strip_suffix(" Arena").unwrap_or(full)
}

pub(crate) struct CreateArena {
    account: String,
    page: WeakEntity<TournamentsPage>,
    name: Entity<InputState>,
    clock: Choices,
    increment: Choices,
    duration: Choices,
    variant: Choices,
    start: Choices,
    start_at: Entity<InputState>,
    password: Entity<InputState>,
    description: Entity<TextareaState>,
    rated: bool,
    creating: kchess_ui_app::loading::Loading,
    editing: Option<Editing>,
    _subscriptions: Vec<Subscription>,
}

impl CreateArena {
    pub(crate) fn edit(
        account: String,
        page: WeakEntity<TournamentsPage>,
        detail: &TournamentDetail,
        window: &mut Window,
        cx: &mut App,
    ) {
        let view = cx.new(|cx| CreateArena::new(account, page, Some(detail), window, cx));
        kchess_ui_board::widgets::open_dialog(window, cx, move |dialog, _, _| {
            dialog
                .title(text::tournaments::EDIT_ARENA)
                .w(DialogSize::Medium)
                .child(view.clone())
        });
    }

    pub(crate) fn open(
        account: String,
        page: WeakEntity<TournamentsPage>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let view = cx.new(|cx| CreateArena::new(account, page, None, window, cx));
        kchess_ui_board::widgets::open_dialog(window, cx, move |dialog, _, _| {
            dialog
                .title(text::tournaments::CREATE_AN_ARENA)
                .w(DialogSize::Medium)
                .child(view.clone())
        });
    }

    fn new(
        account: String,
        page: WeakEntity<TournamentsPage>,
        editing: Option<&TournamentDetail>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> CreateArena {
        let summary = editing.map(|detail| &detail.summary);
        let seconds = |value: &serde_json::Number| value.as_f64().unwrap_or_default();
        let mut select = |items, chosen| form::select(items, chosen, window, cx);
        let clock = select(
            clocks()
                .map(|m| Choice::new(key(m), minutes_label(m)))
                .collect(),
            summary.map_or(key(3.), |summary| key(seconds(&summary.clock.limit) / 60.)),
        );
        let increment = select(
            ARENA_INCREMENTS
                .iter()
                .map(|s| Choice::new(key(*s), format!("+{s} s")))
                .collect(),
            summary.map_or(key(2.), |summary| key(seconds(&summary.clock.increment))),
        );
        let duration = select(
            ARENA_DURATIONS
                .iter()
                .map(|m| Choice::new(key(*m), duration_label(*m)))
                .collect(),
            summary
                .and_then(|summary| summary.minutes.as_ref())
                .map_or(key(60.), |minutes| key(seconds(minutes))),
        );
        let start = select(
            ARENA_WAIT_MINUTES
                .iter()
                .map(|m| Choice::new(key(*m), text::tournaments::in_min(m)))
                .chain(std::iter::once(Choice::new(
                    LATER,
                    text::tournaments::AT_A_SET_TIME,
                )))
                .collect(),
            if summary.is_some() {
                LATER.into()
            } else {
                key(5.)
            },
        );
        let variant = select(
            Choice::variants(),
            summary.map_or("standard".into(), |summary| summary.variant.to_string()),
        );
        let start_at = form::start_input(summary.map(|summary| summary.starts_at), window, cx);
        let mut subscriptions: Vec<Subscription> = [&clock, &increment, &variant, &start]
            .into_iter()
            .map(|select| cx.observe(select, |_, _, cx| cx.notify()))
            .collect();
        subscriptions.push(cx.observe(&start_at, |_, _, cx| cx.notify()));
        let name = summary.map_or(String::new(), |summary| {
            given_name(&summary.name).to_string()
        });
        let description = editing
            .and_then(|detail| detail.description.clone())
            .unwrap_or_default();
        let (name, password, description) = form::text_fields(name, Some(description), window, cx);
        CreateArena {
            account,
            page,
            name,
            clock,
            increment,
            duration,
            variant,
            start,
            start_at,
            password,
            description,
            rated: summary.is_none_or(|summary| summary.rated),
            creating: Default::default(),
            editing: summary.map(|summary| Editing {
                id: summary.id.clone(),
                started: summary.status != TournamentStatus::Created,
                starts_at: summary.starts_at,
            }),
            _subscriptions: subscriptions,
        }
    }

    fn number(select: &Choices, cx: &App) -> f64 {
        select
            .read(cx)
            .selected_value()
            .and_then(|value| value.parse().ok())
            .unwrap_or_default()
    }

    fn later(&self, cx: &App) -> bool {
        self.start
            .read(cx)
            .selected_value()
            .is_some_and(|value| value.as_ref() == LATER)
    }

    fn start_problem(&self, cx: &App) -> Option<&'static str> {
        if !self.later(cx) || self.started() {
            return None;
        }
        form::future_start(&self.start_at, cx)
            .is_none()
            .then_some(text::tournaments::PICK_A_START_TIME_IN_THE.as_str())
    }

    fn playable_here(&self, cx: &App) -> bool {
        kchess_domain::records::time_control::can_board_seek(
            Self::number(&self.clock, cx),
            Self::number(&self.increment, cx),
        )
    }

    fn started(&self) -> bool {
        self.editing.as_ref().is_some_and(|editing| editing.started)
    }

    fn arena(&self, cx: &App) -> Result<NewArena, CoreError> {
        let filled = form::filled;
        let later = self.later(cx);
        let kept_start = self
            .editing
            .as_ref()
            .filter(|editing| editing.started)
            .map(|editing| editing.starts_at);
        NewArena::new(NewArenaFields {
            name: filled(self.name.read(cx).value().trim().to_string()),
            clock_time: Self::number(&self.clock, cx),
            clock_increment: Self::number(&self.increment, cx),
            minutes: Self::number(&self.duration, cx),
            wait_minutes: (!later && kept_start.is_none()).then(|| Self::number(&self.start, cx)),
            start_date: kept_start.or_else(|| {
                later
                    .then(|| kchess_ui::dates::parse_start(&self.start_at.read(cx).value()))
                    .flatten()
                    .map(|at| at as i64)
            }),
            variant: self
                .variant
                .read(cx)
                .selected_value()
                .and_then(|key| Variant::from_key(key))
                .unwrap_or(Variant::Standard),
            rated: self.rated,
            password: filled(self.password.read(cx).value().to_string()),
            description: filled(self.description.read(cx).value().trim().to_string()),
        })
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.creating.busy() || self.start_problem(cx).is_some() {
            return;
        }
        let turn = self.creating.start();
        cx.notify();
        let account = Username::new(self.account.clone());
        let arena = self.arena(cx);
        let call = match &self.editing {
            Some(editing) => cx
                .global::<AppCore>()
                .request(calls::build(|| {
                    Ok(calls::UpdateTournament {
                        account: account?,
                        id: TournamentId::new(editing.id.clone())?,
                        arena: arena?,
                    })
                }))
                .boxed_local(),
            None => cx
                .global::<AppCore>()
                .request(calls::build(|| {
                    Ok(calls::CreateTournament {
                        account: account?,
                        arena: arena?,
                    })
                }))
                .boxed_local(),
        };
        form::settle_saved(
            call,
            (turn, |this: &mut Self| &mut this.creating),
            self.editing.is_some(),
            self.page.clone(),
            window,
            cx,
        );
    }
}

impl CreateArena {
    fn render_footer(
        &self,
        blocked: bool,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        kchess_ui_board::widgets::dialog_footer(
            self.creating.error().map(|error| ("arena-error", error)),
            None,
            [
                Button::new("arena-cancel")
                    .ghost()
                    .label(text::CANCEL)
                    .on_click(|_, window, cx| window.close_dialog(cx))
                    .into_any_element(),
                Button::new("arena-create")
                    .primary()
                    .icon(icon(if self.editing.is_some() {
                        "check"
                    } else {
                        "plus"
                    }))
                    .label(if self.editing.is_some() {
                        text::tournaments::SAVE
                    } else {
                        text::tournaments::CREATE_ARENA
                    })
                    .loading(self.creating.busy())
                    .disabled(blocked || self.creating.busy())
                    .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)))
                    .into_any_element(),
            ],
            palette,
        )
    }
}

impl Render for CreateArena {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let later = self.later(cx);
        let started = self.started();
        let problem = self.start_problem(cx);
        let playable = self.playable_here(cx);
        let pair = |a: Div, b: Div| h_flex().gap(space::L).child(a.flex_1()).child(b.flex_1());
        let chosen = |label: text::Message, choices: &Choices| {
            widgets::field(
                label.as_str(),
                Select::new(choices).accessibility_label(label),
                None,
                &palette,
            )
        };
        v_flex()
            .gap(space::M)
            .child(widgets::field(
                text::NAME.as_str(),
                Input::new(&self.name).aria_label(text::NAME),
                None,
                &palette,
            ))
            .child(pair(
                chosen(text::tournaments::CLOCK, &self.clock),
                chosen(text::tournaments::INCREMENT, &self.increment),
            ))
            .child(pair(
                chosen(text::tournaments::DURATION, &self.duration),
                chosen(text::tournaments::VARIANT, &self.variant),
            ))
            .when(!started, |form| {
                form.child(if later {
                    pair(
                        chosen(text::tournaments::STARTS, &self.start),
                        widgets::field(
                            text::tournaments::START_TIME.as_str(),
                            Input::new(&self.start_at).aria_label(text::tournaments::START_TIME),
                            problem.map(SharedString::from),
                            &palette,
                        ),
                    )
                } else {
                    chosen(text::tournaments::STARTS, &self.start)
                })
            })
            .child(widgets::field(
                text::tournaments::ENTRY_CODE.as_str(),
                widgets::secret_input(&self.password, text::tournaments::ENTRY_CODE, cx),
                None,
                &palette,
            ))
            .child(widgets::field(
                text::tournaments::DESCRIPTION.as_str(),
                Textarea::new(&self.description).aria_label(text::tournaments::DESCRIPTION),
                None,
                &palette,
            ))
            .child(form::rated_switch(
                "arena-rated",
                self.rated,
                |this: &mut Self| &mut this.rated,
                cx,
            ))
            .when(!playable, |form| {
                form.child(
                    h_flex()
                        .gap(space::S)
                        .p(space::M)
                        .rounded(radii::BOX)
                        .bg(palette.accented)
                        .text_size(font::BODY)
                        .child(icon("eye").size(icon_size::MEDIUM).flex_none())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(text::tournaments::KCHESS_CAN_PLAY_ONLY_RAPID_AND),
                        ),
                )
            })
            .when(self.creating.needs_reconnect(), |form| {
                form.child(form::reconnect("arena-reconnect", &self.account))
            })
            .child(self.render_footer(problem.is_some(), &palette, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::duration_label;
    use super::given_name;
    use super::minutes_label;
    use super::next_round_hour;

    #[test]
    fn an_edited_arenas_name_is_the_one_it_was_given() {
        assert_eq!(given_name("Club Night Arena"), "Club Night");
        assert_eq!(given_name("Arena of Champions"), "Arena of Champions");
    }

    #[test]
    fn choices_read_like_lichess() {
        assert_eq!(minutes_label(0.5), "½ min");
        assert_eq!(minutes_label(3.), "3 min");
        assert_eq!(duration_label(90.), "90 min");
        assert_eq!(duration_label(120.), "2 h");
    }

    #[test]
    fn the_next_round_hour_is_an_hour_away_and_skips_the_spring_forward_gap() {
        let zone = jiff::tz::TimeZone::get("America/New_York").unwrap();
        let at = |day, hour, minute, second| {
            jiff::civil::date(2026, 3, day)
                .at(hour, minute, second, 0)
                .to_zoned_datetime(zone.clone())
                .unwrap()
        };
        let said = |hour: &jiff::ZonedDateTime| {
            kchess_ui::dates::start_field(hour.timestamp().as_millisecond() as f64)
        };

        assert_eq!(next_round_hour(&at(9, 14, 59, 50)), said(&at(9, 16, 0, 0)));
        assert_eq!(next_round_hour(&at(9, 14, 0, 0)), said(&at(9, 15, 0, 0)));

        assert_eq!(next_round_hour(&at(8, 0, 30, 0)), said(&at(8, 3, 0, 0)));

        assert_eq!(next_round_hour(&at(8, 1, 30, 0)), said(&at(8, 4, 0, 0)));
    }
}
