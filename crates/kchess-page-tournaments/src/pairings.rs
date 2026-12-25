use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::Variant;
use kchess_contracts::calls;
use kchess_contracts::check::{DatabaseName, GameId, LichessId, Username};
use kchess_contracts::types::{
    BulkClock, BulkPair, BulkPairing, BulkRule, NewBulkPairing, NewBulkPairingFields, Reply,
};
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::direction::h_flex;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::relabel::Placeholder as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui_nav::link::{Link, follow};

use super::create::clocks;
use kchess_domain::misc::constants::ARENA_INCREMENTS;
use kchess_ui::icon;
use kchess_ui::theme::{Palette, radii};
use kchess_ui_app::core::AppCore;
use kchess_ui_app::loading::Loading;
use kchess_ui_board::widgets::{self, Choice};

type Choices = Entity<SelectState<Vec<Choice>>>;

const CORRESPONDENCE: &str = "correspondence";
const DAYS: [u32; 7] = [1, 2, 3, 5, 7, 10, 14];
const PAIR_IN_MINUTES: [(u32, kchess_ui::text::Message); 8] = [
    (0, text::tournaments::NOW),
    (5, text::tournaments::IN_5_MIN),
    (15, text::tournaments::IN_15_MIN),
    (30, text::tournaments::IN_30_MIN),
    (60, text::tournaments::IN_1_H),
    (180, text::tournaments::IN_3_H),
    (720, text::tournaments::IN_12_H),
    (1440, text::tournaments::IN_24_H),
];
const WHEN_THEY_MOVE: &str = "move";
const CLOCKS_START: [(&str, kchess_ui::text::Message); 4] = [
    (WHEN_THEY_MOVE, text::tournaments::WHEN_THE_PLAYERS_MOVE),
    ("0", text::tournaments::WITH_THE_GAMES),
    ("1", text::tournaments::N1_MIN_AFTER),
    ("5", text::tournaments::N5_MIN_AFTER),
];

fn rule_label(rule: BulkRule) -> &'static str {
    match rule {
        BulkRule::NoAbort => text::tournaments::NO_ABORTING.as_str(),
        BulkRule::NoRematch => text::tournaments::NO_REMATCHES.as_str(),
        BulkRule::NoGiveTime => text::tournaments::NO_GIVING_TIME.as_str(),
        BulkRule::NoClaimWin => text::tournaments::NO_CLAIMING_A_WIN.as_str(),
        BulkRule::NoEarlyDraw => text::tournaments::NO_EARLY_DRAWS.as_str(),
    }
}

fn clock_label(bulk: &BulkPairing) -> String {
    match bulk.clock {
        Some(clock) => format!(
            "{}+{}",
            widgets::clock_minutes(f64::from(clock.limit) / 60.),
            clock.increment
        ),
        None => text::SPEED_CORRESPONDENCE.into(),
    }
}

fn time_label(millis: i64) -> String {
    kchess_ui::dates::local_format(millis as f64, kchess_ui::locale::Form::DateTime)
}

struct PairRow {
    white: Choices,
    black: Choices,
}

struct Form {
    pairs: Vec<PairRow>,
    clock: Choices,
    increment: Choices,
    days: Choices,
    variant: Choices,
    pair_in: Choices,
    clocks_start: Choices,
    fen: Entity<InputState>,
    rated: bool,
    message: bool,
    rules: Vec<BulkRule>,
}

pub(crate) struct BulkPairings {
    account: String,
    list: Option<Vec<BulkPairing>>,
    loading: Loading,
    acting: Loading,
    form: Option<Form>,
    _subscriptions: Vec<Subscription>,
}

fn day_choices() -> Vec<Choice> {
    DAYS.iter()
        .map(|d| {
            Choice::new(
                d.to_string(),
                text::tournaments::wait_days(text::Count::from(*d)),
            )
        })
        .collect()
}

impl BulkPairings {
    pub(crate) fn open(account: String, window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| {
            let mut view = BulkPairings {
                account,
                list: None,
                loading: Loading::default(),
                acting: Loading::default(),
                form: None,
                _subscriptions: Vec::new(),
            };
            view.refresh(cx);
            view
        });
        widgets::open_dialog(window, cx, move |dialog, _, _| {
            dialog
                .title(text::tournaments::BULK_PAIRINGS)
                .w(DialogSize::Large)
                .child(view.clone())
        });
    }

    fn players(cx: &App) -> Vec<String> {
        kchess_ui_app::accounts::handle(cx).read(cx).connected()
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let request = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::BulkPairings {
                account: Username::new(self.account.clone())?,
            })
        }));
        self.loading.load_reply(
            cx,
            "bulk-pairings",
            |view: &mut BulkPairings| &mut view.loading,
            request,
            |view, answer, _| {
                if let Ok(Reply::Done(list)) = answer {
                    view.list = Some(list);
                }
            },
        );
    }

    fn act<T: 'static>(
        &mut self,
        request: impl std::future::Future<Output = Result<Reply<T>, kchess_contracts::CoreError>>
        + 'static,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.acting.busy() {
            return;
        }
        let turn = self.acting.start();
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let answer = request.await;
            this.update_in(cx, |this, window, cx| {
                if !this.acting.settle_reply(turn, "bulk-pairings", &answer) {
                    return;
                }
                match answer {
                    Ok(Reply::Done(value)) => {
                        done(this, value, window, cx);
                        this.refresh(cx);
                    }
                    Ok(Reply::NeedsReconnect) => {}
                    Err(_) => this.refresh(cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn start_clocks(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let request = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::StartBulkPairingClocks {
                account: Username::new(self.account.clone())?,
                id: LichessId::new(id)?,
            })
        }));
        self.act(
            request,
            |_, _, window, cx| window.push_notice(text::tournaments::CLOCKS_STARTED, cx),
            window,
            cx,
        );
    }

    fn start_game_clocks(
        &mut self,
        game: String,
        white: String,
        black: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let request = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::StartGameClocks {
                game: GameId::new(game)?,
                white: Username::new(white)?,
                black: Username::new(black)?,
            })
        }));
        self.act(
            request,
            |_, _, window, cx| window.push_notice(text::tournaments::CLOCKS_STARTED, cx),
            window,
            cx,
        );
    }

    fn cancel(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let request = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::CancelBulkPairing {
                account: Username::new(self.account.clone())?,
                id: LichessId::new(id)?,
            })
        }));
        self.act(request, |_, _, _, _| {}, window, cx);
    }

    fn save_games(&mut self, bulk: &BulkPairing, window: &mut Window, cx: &mut Context<Self>) {
        let name =
            text::tournaments::bulk_pairing(kchess_ui::dates::start_field(bulk.pair_at as f64));
        let request = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::BulkPairingGames {
                account: Username::new(self.account.clone())?,
                id: LichessId::new(bulk.id.clone())?,
                name: DatabaseName::new(name)?,
            })
        }));
        self.act(
            request,
            |_, saved, window, cx| {
                window.push_notice(
                    text::tournaments::saved_the_games_to(&saved.database.name),
                    cx,
                )
            },
            window,
            cx,
        );
    }

    fn new_pairing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut select = |items: Vec<Choice>, chosen: String, cx: &mut Context<Self>| {
            let state = cx.new(|cx| SelectState::new(items, None, window, cx));
            state.update(cx, |state, cx| {
                state.set_selected_value(&SharedString::from(chosen), window, cx)
            });
            self._subscriptions
                .push(cx.observe(&state, |_, _, cx| cx.notify()));
            state
        };
        let clock = select(
            clocks()
                .map(|m| {
                    Choice::new(
                        m.to_string(),
                        text::tournaments::min_2(widgets::clock_minutes(m)),
                    )
                })
                .chain(std::iter::once(Choice::new(
                    CORRESPONDENCE,
                    text::SPEED_CORRESPONDENCE,
                )))
                .collect(),
            "10".into(),
            cx,
        );
        let increment = select(
            ARENA_INCREMENTS
                .iter()
                .map(|s| Choice::new(s.to_string(), format!("+{s} s")))
                .collect(),
            "0".into(),
            cx,
        );
        let days = select(day_choices(), "3".into(), cx);
        let variant = select(
            kchess_domain::variant::Variant::ALL
                .iter()
                .map(|variant| {
                    Choice::new(variant.as_str(), text::variant_named(*variant).as_str())
                })
                .collect(),
            "standard".into(),
            cx,
        );
        let pair_in = select(
            PAIR_IN_MINUTES
                .iter()
                .map(|(minutes, label)| Choice::new(minutes.to_string(), *label))
                .collect(),
            "0".into(),
            cx,
        );
        let clocks_start = select(
            CLOCKS_START
                .iter()
                .map(|(value, label)| Choice::new(*value, *label))
                .collect(),
            WHEN_THEY_MOVE.into(),
            cx,
        );
        let fen = cx.new(|cx| {
            InputState::new(window, cx).placeholder_in_language(
                text::tournaments::THE_USUAL_START,
                window,
                cx,
            )
        });
        self.form = Some(Form {
            pairs: Vec::new(),
            clock,
            increment,
            days,
            variant,
            pair_in,
            clocks_start,
            fen,
            rated: false,
            message: true,
            rules: Vec::new(),
        });
        self.add_pair(window, cx);
        self.acting.clear_error();
        cx.notify();
    }

    fn add_pair(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let players = Self::players(cx);
        let Some(form) = &self.form else {
            return;
        };
        let taken = form.pairs.len() * 2;
        let pick = |index: usize| {
            players
                .get(index % players.len().max(1))
                .cloned()
                .unwrap_or_default()
        };
        let (white, black) = (pick(taken), pick(taken + 1));
        let choices: Vec<Choice> = players
            .iter()
            .map(|name| Choice::new(name.clone(), format!("@{name}")))
            .collect();
        let mut select = |chosen: String| {
            let state = cx.new(|cx| SelectState::new(choices.clone(), None, window, cx));
            state.update(cx, |state, cx| {
                state.set_selected_value(&SharedString::from(chosen), window, cx)
            });
            state
        };
        let row = PairRow {
            white: select(white),
            black: select(black),
        };
        if let Some(form) = &mut self.form {
            form.pairs.push(row);
        }
        cx.notify();
    }

    fn chosen(select: &Choices, cx: &App) -> String {
        select
            .read(cx)
            .selected_value()
            .map(|value| value.to_string())
            .unwrap_or_default()
    }

    fn correspondence(form: &Form, cx: &App) -> bool {
        Self::chosen(&form.clock, cx) == CORRESPONDENCE
    }

    fn pairing(form: &Form, cx: &App) -> Result<NewBulkPairing, kchess_contracts::CoreError> {
        let number = |select: &Choices| Self::chosen(select, cx).parse::<f64>().unwrap_or(0.);
        let correspondence = Self::correspondence(form, cx);
        let now = kchess_ui::dates::now_millis();
        let pair_in = number(&form.pair_in) as i64;
        let pair_at = (pair_in > 0).then(|| now + pair_in * 60_000);
        let clocks_start = Self::chosen(&form.clocks_start, cx);
        let start_clocks_at = (clocks_start != WHEN_THEY_MOVE && !correspondence)
            .then(|| pair_at.unwrap_or(now) + clocks_start.parse::<i64>().unwrap_or(0) * 60_000);
        let variant =
            Variant::from_key(&Self::chosen(&form.variant, cx)).unwrap_or(Variant::Standard);
        let fen = form.fen.read(cx).value().trim().to_string();
        NewBulkPairing::new(NewBulkPairingFields {
            pairs: form
                .pairs
                .iter()
                .map(|row| BulkPair {
                    white: Self::chosen(&row.white, cx),
                    black: Self::chosen(&row.black, cx),
                })
                .collect(),
            clock: (!correspondence).then(|| BulkClock {
                limit: (number(&form.clock) * 60.) as u32,
                increment: number(&form.increment) as u32,
            }),
            days: correspondence.then(|| number(&form.days) as u32),
            rated: form.rated,
            variant,
            fen: (variant == Variant::Standard && !fen.is_empty()).then_some(fen),
            pair_at,
            start_clocks_at,
            message: (!form.message).then(|| "{noMessage}".to_string()),
            rules: form.rules.clone(),
        })
    }

    fn schedule(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &self.form else {
            return;
        };
        let request = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::CreateBulkPairing {
                account: Username::new(self.account.clone())?,
                pairing: Self::pairing(form, cx)?,
            })
        }));
        self.act(
            request,
            |this, created, window, cx| {
                this.form = None;
                window.push_notice(
                    text::tournaments::scheduled_games(created.games.len().max(1).into()),
                    cx,
                );
            },
            window,
            cx,
        );
    }

    fn needs_reconnect(&self) -> bool {
        self.loading.needs_reconnect() || self.acting.needs_reconnect()
    }

    fn reconnect_notice(&self) -> Option<AnyElement> {
        self.needs_reconnect().then(|| {
            widgets::reconnect_banner(
                "bulk-reconnect",
                text::tournaments::connect_again_to_allow_bulk_pairings(&self.account),
                true,
            )
            .into_any_element()
        })
    }

    fn bulk_actions(&self, index: usize, bulk: &BulkPairing, cx: &Context<Self>) -> Div {
        let busy = self.acting.busy();
        let paired = bulk.paired_at.is_some();
        let id = bulk.id.clone();
        let (start_id, cancel_id, saved) = (id.clone(), id.clone(), bulk.clone());
        h_flex()
            .gap(space::S)
            .when(paired, |row| {
                row.child(
                    Button::new(("bulk-start-clocks", index))
                        .small()
                        .outline()
                        .icon(icon("timer"))
                        .label(text::tournaments::START_CLOCKS)
                        .disabled(busy)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.start_clocks(start_id.clone(), window, cx)
                        })),
                )
                .child(
                    Button::new(("bulk-save-games", index))
                        .small()
                        .outline()
                        .icon(icon("database"))
                        .label(text::tournaments::SAVE_GAMES)
                        .disabled(busy)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.save_games(&saved, window, cx)
                        })),
                )
            })
            .when(!paired, |row| {
                let page = cx.entity().downgrade();
                row.child(
                    Button::new(("bulk-cancel", index))
                        .small()
                        .outline()
                        .icon(icon("x"))
                        .label(text::tournaments::CANCEL_PAIRING)
                        .accessibility_label(SharedString::from(
                            text::tournaments::cancel_the_pairing_at(time_label(bulk.pair_at)),
                        ))
                        .disabled(busy)
                        .on_click(move |_, window, cx| {
                            let (page, id) = (page.clone(), cancel_id.clone());
                            widgets::confirm(
                                window,
                                cx,
                                gpui_kit::component::button::ButtonVariant::Danger,
                                text::tournaments::CANCEL_THIS_BULK_PAIRING,
                                text::tournaments::ITS_GAMES_WILL_NOT_BE_CREATED,
                                (
                                    text::tournaments::CANCEL_PAIRING,
                                    text::tournaments::KEEP_PAIRING,
                                ),
                                move |window, cx| {
                                    let id = id.clone();
                                    page.update(cx, |this, cx| this.cancel(id, window, cx)).ok();
                                },
                            )
                        }),
                )
            })
    }

    fn bulk_game(
        &self,
        (index, game_index): (usize, usize),
        game: &kchess_contracts::types::BulkGame,
        (paired, players): (bool, &[String]),
        cx: &Context<Self>,
    ) -> Div {
        let busy = self.acting.busy();
        let (id, white, black) = (game.id.clone(), game.white.clone(), game.black.clone());
        let connected = |name: &str| players.iter().any(|known| known.eq_ignore_ascii_case(name));
        let both = connected(&white) && connected(&black);
        let open_id = id.clone();
        h_flex()
            .gap(space::S)
            .items_center()
            .text_size(font::BODY)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(format!("@{white} – @{black}")),
            )
            .when(paired, |row| {
                row.child(
                    Button::new(SharedString::from(format!(
                        "bulk-game-open-{index}-{game_index}"
                    )))
                    .small()
                    .ghost()
                    .icon(icon("eye"))
                    .label(text::DROP_TO_OPEN)
                    .on_click(move |_, window, cx| {
                        follow(Link::OnlineGame(open_id.clone()), window, cx)
                    }),
                )
                .when(both, |row| {
                    row.child(
                        Button::new(SharedString::from(format!(
                            "bulk-game-clocks-{index}-{game_index}"
                        )))
                        .small()
                        .ghost()
                        .icon(icon("timer"))
                        .label(text::tournaments::START_CLOCKS)
                        .accessibility_label(SharedString::from(
                            text::tournaments::start_the_clocks_of(&white, &black),
                        ))
                        .disabled(busy)
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.start_game_clocks(
                                    id.clone(),
                                    white.clone(),
                                    black.clone(),
                                    window,
                                    cx,
                                )
                            },
                        )),
                    )
                })
            })
    }

    fn bulk_card(
        &self,
        index: usize,
        bulk: &BulkPairing,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Div {
        let players = Self::players(cx);
        let paired = bulk.paired_at.is_some();
        let variant = text::variant_key_named(bulk.variant.as_str());
        let summary = format!(
            "{} · {} · {} · {}",
            text::games_count(text::Count::from(bulk.games.len())),
            clock_label(bulk),
            variant,
            if bulk.rated {
                text::tournaments::RATED
            } else {
                text::tournaments::CASUAL
            },
        );
        let mut when = match bulk.paired_at {
            Some(at) => text::tournaments::paired(time_label(at)),
            None => text::tournaments::pairs_at(time_label(bulk.pair_at)),
        };
        if let Some(at) = bulk.start_clocks_at {
            when.push_str(&text::tournaments::clocks_start(time_label(at)));
        }
        let actions = self.bulk_actions(index, bulk, cx);
        let games = bulk.games.iter().enumerate().map(|(game_index, game)| {
            self.bulk_game((index, game_index), game, (paired, &players), cx)
        });
        v_flex()
            .gap(space::S)
            .p(space::M)
            .rounded(radii::BOX)
            .border_1()
            .border_color(palette.border)
            .child(
                h_flex()
                    .justify_between()
                    .gap(space::S)
                    .flex_wrap()
                    .child(
                        v_flex()
                            .gap(space::XXS)
                            .child(div().text_size(font::LARGE).child(summary))
                            .child(widgets::caption(when, palette)),
                    )
                    .child(actions),
            )
            .children(games)
    }

    fn list_view(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let players = Self::players(cx);
        let bulks = self.list.clone().unwrap_or_default();
        let status = if self.list.is_none() {
            (!self.needs_reconnect()).then_some(text::tournaments::LOADING)
        } else if bulks.is_empty() {
            Some(text::tournaments::NONE_SCHEDULED)
        } else {
            None
        };
        v_flex()
            .gap(space::M)
            .children(status.map(|status| {
                div()
                    .text_size(font::BODY)
                    .text_color(palette.text_muted)
                    .child(status)
            }))
            .children(
                bulks
                    .iter()
                    .enumerate()
                    .map(|(index, bulk)| self.bulk_card(index, bulk, cx, palette)),
            )
            .child(widgets::dialog_footer(
                self.acting
                    .error()
                    .or(self.loading.error())
                    .map(|error| ("bulk-error", error)),
                None,
                [
                    Button::new("bulk-close")
                        .ghost()
                        .label(text::tournaments::CLOSE)
                        .on_click(|_, window, cx| window.close_dialog(cx))
                        .into_any_element(),
                    Button::new("bulk-new")
                        .primary()
                        .icon(icon("plus"))
                        .label(text::tournaments::NEW_BULK_PAIRING)
                        .disabled(players.len() < 2 || self.needs_reconnect())
                        .on_click(cx.listener(|this, _, window, cx| this.new_pairing(window, cx)))
                        .into_any_element(),
                ],
                palette,
            ))
    }

    fn pair_row(&self, index: usize, row: &PairRow, several: bool, cx: &Context<Self>) -> Div {
        h_flex()
            .gap(space::S)
            .items_center()
            .child(
                div()
                    .flex_1()
                    .child(
                        Select::new(&row.white).accessibility_label(SharedString::from(
                            text::tournaments::white_in_game(index + 1),
                        )),
                    ),
            )
            .child(div().text_size(font::BODY).child(text::tournaments::VS))
            .child(
                div()
                    .flex_1()
                    .child(
                        Select::new(&row.black).accessibility_label(SharedString::from(
                            text::tournaments::black_in_game(index + 1),
                        )),
                    ),
            )
            .when(several, |line| {
                line.child(
                    Button::new(("bulk-remove-pair", index))
                        .small()
                        .size(kchess_ui::widgets::ICON_TARGET)
                        .ghost()
                        .icon(icon("x"))
                        .accessibility_label(SharedString::from(text::tournaments::remove_game(
                            index + 1,
                        )))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(form) = &mut this.form {
                                form.pairs.remove(index);
                            }
                            cx.notify();
                        })),
                )
            })
    }

    fn form_footer(&self, form: &Form, palette: &Palette, cx: &Context<Self>) -> impl IntoElement {
        let busy = self.acting.busy();
        widgets::dialog_footer(
            self.acting.error().map(|error| ("bulk-error", error)),
            None,
            [
                Button::new("bulk-back")
                    .ghost()
                    .label(text::GO_BACK)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.form = None;
                        this.acting.clear_error();
                        cx.notify();
                    }))
                    .into_any_element(),
                Button::new("bulk-schedule")
                    .primary()
                    .icon(icon("swords"))
                    .label(text::tournaments::SCHEDULE_GAMES)
                    .loading(busy)
                    .disabled(busy || form.pairs.is_empty())
                    .on_click(cx.listener(|this, _, window, cx| this.schedule(window, cx)))
                    .into_any_element(),
            ],
            palette,
        )
    }

    fn form_view(&self, form: &Form, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let correspondence = Self::correspondence(form, cx);
        let standard = Self::chosen(&form.variant, cx) == "standard";
        let several = form.pairs.len() > 1;
        let pair = |a: Div, b: Div| h_flex().gap(space::L).child(a.flex_1()).child(b.flex_1());
        let chosen = |label: text::Message, choices| {
            widgets::field(
                label.as_str(),
                Select::new(choices).accessibility_label(label),
                None,
                palette,
            )
        };
        let rows = form
            .pairs
            .iter()
            .enumerate()
            .map(|(index, row)| self.pair_row(index, row, several, cx));
        let rules = BulkRule::ALL
            .iter()
            .map(|rule| rule_switch(*rule, form.rules.contains(rule), cx));
        v_flex()
            .gap(space::M)
            .child(widgets::field(
                text::GAMES.as_str(),
                v_flex().gap(space::S).children(rows).child(
                    h_flex().child(
                        Button::new("bulk-add-pair")
                            .small()
                            .outline()
                            .icon(icon("plus"))
                            .label(text::tournaments::ADD_GAME)
                            .disabled(form.pairs.len() >= 500)
                            .on_click(cx.listener(|this, _, window, cx| this.add_pair(window, cx))),
                    ),
                ),
                None,
                palette,
            ))
            .child(pair(
                chosen(text::tournaments::CLOCK, &form.clock),
                if correspondence {
                    chosen(text::tournaments::DAYS_PER_MOVE, &form.days)
                } else {
                    chosen(text::tournaments::INCREMENT, &form.increment)
                },
            ))
            .child(pair(
                chosen(text::tournaments::VARIANT, &form.variant),
                chosen(text::tournaments::GAMES_START, &form.pair_in),
            ))
            .when(!correspondence, |column| {
                column.child(chosen(
                    text::tournaments::CLOCKS_START_2,
                    &form.clocks_start,
                ))
            })
            .when(standard, |column| {
                column.child(widgets::field(
                    text::tournaments::STARTING_POSITION_FEN.as_str(),
                    Input::new(&form.fen).aria_label(text::tournaments::STARTING_POSITION_FEN),
                    None,
                    palette,
                ))
            })
            .child(form_switch(
                ("bulk-rated", text::tournaments::RATED.as_str()),
                form.rated,
                |form, on| form.rated = on,
                cx,
            ))
            .child(form_switch(
                (
                    "bulk-message",
                    text::tournaments::MESSAGE_THE_PLAYERS_THEIR_GAME.as_str(),
                ),
                form.message,
                |form, on| form.message = on,
                cx,
            ))
            .children(rules)
            .children(self.reconnect_notice())
            .child(self.form_footer(form, palette, cx))
    }
}

impl Render for BulkPairings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let body = match &self.form {
            Some(form) => self.form_view(form, cx, &palette),
            None => v_flex()
                .gap(space::M)
                .children(self.reconnect_notice())
                .child(self.list_view(cx, &palette)),
        };
        div().id("bulk-pairings").child(body)
    }
}

fn form_switch(
    (id, label): (&'static str, &'static str),
    on: bool,
    set: fn(&mut Form, bool),
    cx: &Context<BulkPairings>,
) -> Div {
    widgets::switch_row(
        id,
        label,
        on,
        false,
        cx.listener(move |this, checked: &bool, _, cx| {
            if let Some(form) = &mut this.form {
                set(form, *checked);
            }
            cx.notify();
        }),
    )
    .text_size(font::LARGE)
}

fn rule_switch(rule: BulkRule, on: bool, cx: &Context<BulkPairings>) -> Div {
    widgets::switch_row(
        format!("bulk-rule-{}", rule.as_str()),
        rule_label(rule),
        on,
        false,
        cx.listener(move |this, checked: &bool, _, cx| {
            if let Some(form) = &mut this.form {
                form.rules.retain(|known| *known != rule);
                if *checked {
                    form.rules.push(rule);
                }
            }
            cx.notify();
        }),
    )
    .text_size(font::LARGE)
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::select::SelectItem as _;

    #[test]
    fn the_first_choice_of_days_is_one_day() {
        let shown: Vec<_> = super::day_choices()
            .iter()
            .take(2)
            .map(|choice| choice.title())
            .collect();
        assert_eq!(shown, ["1 day", "2 days"]);
    }
}
