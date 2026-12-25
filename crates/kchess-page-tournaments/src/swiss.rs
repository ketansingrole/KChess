use futures::FutureExt as _;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::select::Select;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::CoreError;
use kchess_contracts::Variant;
use kchess_contracts::calls;
use kchess_contracts::check::{SWISS_CLOCK_SECONDS, TeamId, TournamentId, Username};
use kchess_contracts::types::{NewSwiss, NewSwissFields, TournamentDetail, TournamentTeam};
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;

use super::TournamentsPage;
use super::form::{self, Choices};
use kchess_ui::theme::Palette;
use kchess_ui_app::core::AppCore;
use kchess_ui_board::widgets::{self, Choice};

const INCREMENT_SECONDS: [u32; 13] = [0, 1, 2, 3, 5, 10, 15, 20, 30, 45, 60, 90, 120];
const ROUNDS: [u32; 20] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 20, 25, 30, 40, 50, 75, 100,
];
const LICHESS_PICKS_WAIT: i64 = -1;
const ROUNDS_STARTED_BY_HAND: i64 = 99_999_999;
const WAITS: [i64; 12] = [
    LICHESS_PICKS_WAIT,
    10,
    30,
    60,
    120,
    300,
    600,
    1800,
    3600,
    86_400,
    604_800,
    ROUNDS_STARTED_BY_HAND,
];

fn listed(choices: &[u32], own: Option<i64>) -> Vec<u32> {
    let own = own.and_then(|own| u32::try_from(own).ok());
    let mut listed: Vec<u32> = choices.iter().copied().chain(own).collect();
    listed.sort_unstable();
    listed.dedup();
    listed
}

fn clock_label(seconds: u32) -> String {
    text::tournaments::min_3(kchess_ui_board::widgets::clock_minutes(
        f64::from(seconds) / 60.,
    ))
}

fn wait_label(seconds: i64) -> String {
    match seconds {
        LICHESS_PICKS_WAIT => text::tournaments::AUTOMATIC.into(),
        ROUNDS_STARTED_BY_HAND => text::tournaments::START_EACH_ROUND_BY_HAND.into(),
        s if s < 60 => text::tournaments::wait_seconds(s),
        s if s < 3600 => text::tournaments::wait_minutes(s / 60),
        s if s < 86_400 => text::tournaments::wait_hours(s / 3600),
        s if s < 604_800 => text::tournaments::wait_days(text::Count::of((s / 86_400) as f64)),
        _ => text::tournaments::N1_WEEK.into(),
    }
}

enum Target {
    Team,
    Event(String),
}

pub(crate) struct SwissForm {
    account: String,
    page: WeakEntity<TournamentsPage>,
    target: Target,
    team: Choices,
    name: Entity<InputState>,
    clock: Choices,
    increment: Choices,
    rounds: Choices,
    wait: Choices,
    variant: Choices,
    start_at: Entity<InputState>,
    password: Entity<InputState>,
    description: Entity<TextareaState>,
    rated: bool,
    started: bool,
    saving: kchess_ui_app::loading::Loading,
    _subscriptions: Vec<Subscription>,
}

impl SwissForm {
    pub(crate) fn create(
        account: String,
        teams: Vec<TournamentTeam>,
        page: WeakEntity<TournamentsPage>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let view = cx.new(|cx| SwissForm::new(account, teams, page, None, window, cx));
        widgets::open_dialog(window, cx, move |dialog, _, _| {
            dialog
                .title(text::tournaments::CREATE_A_SWISS_EVENT)
                .w(DialogSize::Medium)
                .child(view.clone())
        });
    }

    pub(crate) fn edit(
        account: String,
        page: WeakEntity<TournamentsPage>,
        detail: &TournamentDetail,
        window: &mut Window,
        cx: &mut App,
    ) {
        let view = cx.new(|cx| SwissForm::new(account, Vec::new(), page, Some(detail), window, cx));
        widgets::open_dialog(window, cx, move |dialog, _, _| {
            dialog
                .title(text::tournaments::EDIT_SWISS)
                .w(DialogSize::Medium)
                .child(view.clone())
        });
    }

    fn new(
        account: String,
        teams: Vec<TournamentTeam>,
        page: WeakEntity<TournamentsPage>,
        editing: Option<&TournamentDetail>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> SwissForm {
        let summary = editing.map(|detail| &detail.summary);
        let whole = |value: &serde_json::Number| value.as_f64().unwrap_or_default() as i64;
        let mut select = |items, chosen| form::select(items, chosen, window, cx);
        let first_team = teams
            .first()
            .map(|team| team.id.clone())
            .unwrap_or_default();
        let team = select(
            teams
                .iter()
                .map(|team| Choice::new(team.id.clone(), team.name.clone()))
                .collect(),
            first_team,
        );
        let own_limit = summary.map(|summary| whole(&summary.clock.limit));
        let clock = select(
            listed(&SWISS_CLOCK_SECONDS, own_limit)
                .into_iter()
                .filter(|seconds| *seconds > 0 || own_limit == Some(0))
                .map(|seconds| Choice::new(seconds.to_string(), clock_label(seconds)))
                .collect(),
            own_limit.unwrap_or(600).to_string(),
        );
        let own_increment = summary.map(|summary| whole(&summary.clock.increment));
        let increment = select(
            listed(&INCREMENT_SECONDS, own_increment)
                .into_iter()
                .map(|s| Choice::new(s.to_string(), format!("+{s} s")))
                .collect(),
            own_increment.unwrap_or(5).to_string(),
        );
        let own_rounds = summary
            .and_then(|summary| summary.nb_rounds.as_ref())
            .map(whole);
        let rounds = select(
            listed(&ROUNDS, own_rounds)
                .into_iter()
                .map(|n| Choice::new(n.to_string(), n.to_string()))
                .collect(),
            own_rounds.unwrap_or(7).to_string(),
        );
        let wait = select(
            WAITS
                .iter()
                .map(|s| Choice::new(s.to_string(), wait_label(*s)))
                .collect(),
            LICHESS_PICKS_WAIT.to_string(),
        );
        let variant = select(
            Choice::variants(),
            summary.map_or("standard".into(), |summary| summary.variant.to_string()),
        );
        let start_at = form::start_input(summary.map(|summary| summary.starts_at), window, cx);
        let name = summary.map_or(String::new(), |summary| summary.name.clone());
        let subscriptions = vec![cx.observe(&start_at, |_, _, cx| cx.notify())];
        let (name, password, description) = form::text_fields(name, None, window, cx);
        SwissForm {
            account,
            page,
            target: match summary {
                Some(summary) => Target::Event(summary.id.clone()),
                None => Target::Team,
            },
            team,
            name,
            clock,
            increment,
            rounds,
            wait,
            variant,
            start_at,
            password,
            description,
            rated: summary.is_none_or(|summary| summary.rated),
            started: summary.is_some_and(|summary| {
                summary.status != kchess_contracts::types::TournamentStatus::Created
            }),
            saving: Default::default(),
            _subscriptions: subscriptions,
        }
    }

    fn chosen(select: &Choices, cx: &App) -> String {
        select
            .read(cx)
            .selected_value()
            .map(|value| value.to_string())
            .unwrap_or_default()
    }

    fn number<T: std::str::FromStr + Default>(select: &Choices, cx: &App) -> T {
        Self::chosen(select, cx).parse().unwrap_or_default()
    }

    fn start(&self, cx: &App) -> Option<f64> {
        if self.started {
            return None;
        }
        form::future_start(&self.start_at, cx)
    }

    fn start_problem(&self, cx: &App) -> Option<SharedString> {
        (!self.started && self.start(cx).is_none())
            .then_some(text::tournaments::PICK_A_START_TIME_IN_THE.text())
    }

    fn swiss(&self, cx: &App) -> Result<NewSwiss, CoreError> {
        let filled = form::filled;
        let wait: i64 = Self::number(&self.wait, cx);
        NewSwiss::new(NewSwissFields {
            name: filled(self.name.read(cx).value().trim().to_string()),
            clock_limit: Self::number(&self.clock, cx),
            clock_increment: Self::number(&self.increment, cx),
            nb_rounds: Self::number(&self.rounds, cx),
            starts_at: self.start(cx).map(|at| at as i64),
            round_interval: (wait != LICHESS_PICKS_WAIT).then_some(wait),
            variant: Variant::from_key(&Self::chosen(&self.variant, cx))
                .unwrap_or(Variant::Standard),
            rated: self.rated,
            password: filled(self.password.read(cx).value().to_string()),
            description: filled(self.description.read(cx).value().trim().to_string()),
        })
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving.busy() || self.start_problem(cx).is_some() {
            return;
        }
        let turn = self.saving.start();
        cx.notify();
        let account = Username::new(self.account.clone());
        let swiss = self.swiss(cx);
        let call = match &self.target {
            Target::Event(id) => cx
                .global::<AppCore>()
                .request(calls::build(|| {
                    Ok(calls::UpdateSwiss {
                        account: account?,
                        id: TournamentId::new(id.clone())?,
                        swiss: swiss?,
                    })
                }))
                .boxed_local(),
            Target::Team => cx
                .global::<AppCore>()
                .request(calls::build(|| {
                    Ok(calls::CreateSwiss {
                        account: account?,
                        team: TeamId::new(Self::chosen(&self.team, cx))?,
                        swiss: swiss?,
                    })
                }))
                .boxed_local(),
        };
        form::settle_saved(
            call,
            (turn, |this: &mut Self| &mut this.saving),
            matches!(self.target, Target::Event(_)),
            self.page.clone(),
            window,
            cx,
        );
    }
}

impl SwissForm {
    fn render_variant_start(&self, problem: Option<SharedString>, palette: &Palette) -> Div {
        let started = self.started;
        h_flex()
            .gap(space::L)
            .child(
                widgets::field(
                    text::tournaments::VARIANT.as_str(),
                    Select::new(&self.variant).accessibility_label(text::tournaments::VARIANT),
                    None,
                    palette,
                )
                .flex_1(),
            )
            .when(!started, |row| {
                row.child(
                    widgets::field(
                        text::tournaments::START_TIME.as_str(),
                        Input::new(&self.start_at).aria_label(text::tournaments::START_TIME),
                        problem,
                        palette,
                    )
                    .flex_1(),
                )
            })
    }
}

impl Render for SwissForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let problem = self.start_problem(cx);
        let invalid = problem.is_some();
        let creating = matches!(self.target, Target::Team);
        let pair = |a: Div, b: Div| h_flex().gap(space::L).child(a.flex_1()).child(b.flex_1());
        v_flex()
            .gap(space::M)
            .when(creating, |form| {
                form.child(widgets::field(
                    text::tournaments::TEAM.as_str(),
                    Select::new(&self.team).accessibility_label(text::tournaments::TEAM),
                    None,
                    &palette,
                ))
            })
            .child(widgets::field(
                text::NAME.as_str(),
                Input::new(&self.name).aria_label(text::NAME),
                None,
                &palette,
            ))
            .child(pair(
                widgets::field(
                    text::tournaments::CLOCK.as_str(),
                    Select::new(&self.clock).accessibility_label(text::tournaments::CLOCK),
                    None,
                    &palette,
                ),
                widgets::field(
                    text::tournaments::INCREMENT.as_str(),
                    Select::new(&self.increment).accessibility_label(text::tournaments::INCREMENT),
                    None,
                    &palette,
                ),
            ))
            .child(pair(
                widgets::field(
                    text::tournaments::ROUNDS_2.as_str(),
                    Select::new(&self.rounds).accessibility_label(text::tournaments::ROUNDS_2),
                    None,
                    &palette,
                ),
                widgets::field(
                    text::tournaments::BETWEEN_ROUNDS.as_str(),
                    Select::new(&self.wait).accessibility_label(text::tournaments::BETWEEN_ROUNDS),
                    None,
                    &palette,
                ),
            ))
            .child(self.render_variant_start(problem, &palette))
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
                "swiss-rated",
                self.rated,
                |this: &mut Self| &mut this.rated,
                cx,
            ))
            .when(self.saving.needs_reconnect(), |form| {
                form.child(form::reconnect("swiss-reconnect", &self.account))
            })
            .child(super::organise::dialog_buttons(
                "swiss",
                if creating {
                    (text::tournaments::CREATE_SWISS.as_str(), "plus")
                } else {
                    (text::tournaments::SAVE.as_str(), "check")
                },
                self.saving.error(),
                self.saving.busy(),
                invalid,
                cx.listener(|this, _, window, cx| this.submit(window, cx)),
                &palette,
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::LICHESS_PICKS_WAIT;
    use super::ROUNDS_STARTED_BY_HAND;
    use super::clock_label;
    use super::wait_label;

    #[test]
    fn choices_read_like_lichess() {
        assert_eq!(clock_label(30), "½ min");
        assert_eq!(clock_label(600), "10 min");
        assert_eq!(wait_label(LICHESS_PICKS_WAIT), "Automatic");
        assert_eq!(
            wait_label(ROUNDS_STARTED_BY_HAND),
            "Start each round by hand"
        );
        assert_eq!(wait_label(30), "30 s");
        assert_eq!(wait_label(1800), "30 min");
        assert_eq!(wait_label(86_400), "1 day");
        assert_eq!(wait_label(604_800), "1 week");
    }
}
