#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![warn(unreachable_pub)]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_types,
        reason = "tests write their fixtures as JSON"
    )
)]

use kchess_hack as _;
use kchess_ui::relabel::Placeholder as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::font::TextRole as _;
use kchess_ui::theme::icon_size;

use kchess_ui::theme;
use kchess_ui_app::{accounts, loading, log, prefs, settings, timer};
use kchess_ui_board::{board, export, notation, sound, widgets};
use kchess_ui_nav::{part, play_layout};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Disableable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::h_flex;
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::{Page, PageView};

use crate::board::{BoardEvent, ChessBoard};
use crate::export::Exporter;
use crate::play_layout::{PAGE_BOTTOM, PAGE_TOP, PlayLayout, side_padding};
use crate::state::{OnlineHandle, OnlineState, Phase};
use crate::theme::{Palette, radii};
use crate::widgets::Pressable as _;
use crate::widgets::{Choice, KeyboardFocus as _, Pill};
use form::variant_choices;
use kchess_contracts::types::{ChallengeColor, ChatRoom};
use kchess_domain::misc::constants::CORRESPONDENCE_DAYS;
use kchess_domain::records::time_control::{
    can_direct_challenge, can_play_online, perf_for, total_seconds,
};
use kchess_domain::variant::Variant;
use kchess_ui::icon;

mod bots;
mod chat;
mod form;
mod game;
mod game_link;
pub mod host;
mod lists;
pub mod state;

const TIME_CONTROLS: [(f64, kchess_ui::text::Message); 6] = [
    (3., text::SPEED_BLITZ),
    (5., text::SPEED_BLITZ),
    (10., text::SPEED_RAPID),
    (15., text::SPEED_RAPID),
    (30., text::SPEED_CLASSICAL),
    (60., text::SPEED_CLASSICAL),
];
const INCREMENTS: [f64; 7] = [0., 1., 2., 3., 5., 10., 20.];

pub(crate) fn summary(form: &crate::state::Form, variant_label: Option<&str>) -> String {
    let variant = variant_label
        .filter(|_| form.variant != Variant::Standard)
        .map(|label| format!("{label} · "))
        .unwrap_or_default();
    let variant = if form.computer {
        text::online::lichess_ai_level(form.level, &variant)
    } else {
        variant
    };
    let mode = if form.rated && !form.computer {
        text::online::RATED
    } else {
        text::online::CASUAL
    };
    if form.correspondence {
        format!(
            "{variant}{} · {mode}",
            kchess_ui::text::days_per_move(form.days.max(0.).round() as u64)
        )
    } else {
        format!(
            "{variant}{}+{} · {} · {mode}",
            form.minutes,
            form.increment,
            perf_for(form.minutes, form.increment)
        )
    }
}

pub struct OnlinePage {
    board: Entity<ChessBoard>,
    target: Entity<InputState>,
    account_select: Entity<SelectState<Vec<Choice>>>,
    variant_select: Entity<SelectState<Vec<Choice>>>,
    synced_form: (String, Variant),
    chat_input: Entity<InputState>,
    chat_read: usize,
    chat_game: String,
    exporter: Entity<Exporter>,
    previews: crate::board::Previews,
    game_panel: Entity<crate::part::Part<OnlinePage>>,
    layout: PlayLayout,
    focus: FocusHandle,
    wheel: kchess_ui_board::game::view::Wheel,
    pending: Option<Pending>,
    game_link: game_link::GameLink,
    bots: bots::Bots,
    _subscriptions: Vec<Subscription>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pending {
    game: String,
    after: usize,
    pub uci: String,
}

impl Focusable for OnlinePage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl OnlinePage {
    fn follow_form(
        target: &Entity<InputState>,
        variant_select: &Entity<SelectState<Vec<Choice>>>,
        account_select: &Entity<SelectState<Vec<Choice>>>,
        cx: &mut Context<Self>,
    ) -> [Subscription; 3] {
        [
            cx.subscribe(target, |_, input, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    let text = input.read(cx).value().to_string();
                    crate::state::handle(cx).update(cx, |online, cx| {
                        online.form.target = text;
                        cx.notify();
                    });
                }
            }),
            cx.subscribe(
                variant_select,
                |_, _, event: &SelectEvent<Vec<Choice>>, cx| {
                    if let SelectEvent::Confirm(Some(variant)) = event
                        && let Some(variant) = Variant::from_key(variant)
                    {
                        crate::state::handle(cx).update(cx, |online, cx| {
                            online.form.variant = variant;
                            cx.notify();
                        });
                    }
                },
            ),
            cx.subscribe(
                account_select,
                |_, _, event: &SelectEvent<Vec<Choice>>, cx| {
                    if let SelectEvent::Confirm(Some(account)) = event {
                        crate::state::set_active_account(account, cx);
                        crate::accounts::handle(cx).update(cx, |_, cx| cx.notify());
                        crate::state::handle(cx).update(cx, |online, cx| online.stay_connected(cx));
                    }
                },
            ),
        ]
    }

    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> OnlinePage {
        crate::prefs::observe(cx, |prefs| (prefs.chat_open, prefs.chat_spectators));
        let online = cx.global::<OnlineHandle>().0.clone();
        let accounts = crate::accounts::handle(cx);
        let board = cx.new(|_| {
            ChessBoard::new(crate::board::BoardState::shown(
                "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w",
                kchess_domain::variant::Variant::Standard,
                shakmaty::Color::White,
                None,
            ))
        });
        let form = online.read(cx).form.clone();
        let target = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder_in_language(text::online::LICHESS_USERNAME, window, cx)
                .default_value(form.target.clone())
        });
        let variant_select =
            cx.new(|cx| kchess_ui::relabel::select(variant_choices, None, window, cx));
        variant_select.update(cx, |select, cx| {
            select.set_selected_value(&SharedString::from(form.variant.as_str()), window, cx)
        });
        let account_select = cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));
        let chat_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder_in_language(
                text::online::MESSAGE_YOUR_OPPONENT,
                window,
                cx,
            )
        });
        let settings = cx.global::<crate::settings::SettingsHandle>().0.clone();
        let [target_sub, variant_sub, account_sub] =
            Self::follow_form(&target, &variant_select, &account_select, cx);
        let subscriptions = vec![
            cx.subscribe(
                &settings,
                |this, _, _: &crate::settings::SettingsChanged, cx| this.redraw(cx),
            ),
            cx.observe_in(&online, window, |this, online, window, cx| {
                this.sync_form(window, cx);
                let games = &online.read(cx).ongoing;
                this.previews
                    .retain(|id| games.iter().any(|game| game.game_id == *id));
                this.redraw(cx);
                this.read_chat(cx);
                cx.notify();
            }),
            cx.observe_in(&accounts, window, |this, _, window, cx| {
                this.sync_accounts(window, cx);
            }),
            cx.subscribe(&board, |this, _, event: &BoardEvent, cx| {
                if let BoardEvent::Move(uci) = event {
                    this.board_move(uci.clone(), cx);
                }
            }),
            target_sub,
            variant_sub,
            account_sub,
            cx.subscribe_in(
                &chat_input,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.send_chat(None, window, cx);
                    }
                },
            ),
        ];
        let mut page = OnlinePage {
            board,
            target,
            account_select,
            variant_select,
            synced_form: (form.target, form.variant),
            chat_input,
            chat_read: 0,
            chat_game: String::new(),
            exporter: cx.new(|_| Exporter::default()),
            previews: Default::default(),
            game_panel: crate::part::Part::panel(
                |this, window, cx| this.render_game_panel(window, cx),
                cx,
            ),
            layout: PlayLayout::new(cx),
            focus: cx.focus_handle(),
            wheel: Default::default(),
            pending: None,
            game_link: Default::default(),
            bots: Default::default(),
            _subscriptions: subscriptions,
        };
        page.sync_accounts(window, cx);
        page.redraw(cx);
        page.read_chat(cx);
        page
    }

    pub(crate) fn shown(&mut self, cx: &mut Context<Self>) {
        crate::state::handle(cx).update(cx, |online, cx| online.refresh_ongoing(cx));
        if !crate::accounts::handle(cx).read(cx).connected().is_empty() {
            self.load_bots(cx);
        }
    }

    pub(crate) fn challenge(
        &mut self,
        username: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.challenge_rated(username, false, window, cx);
    }

    pub(crate) fn challenge_rated(
        &mut self,
        username: &str,
        rated: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        crate::state::handle(cx).update(cx, |online, cx| {
            online.form.rated = rated;
            cx.notify();
        });
        self.challenge_keeping_rated(username, window, cx);
    }

    pub(crate) fn challenge_keeping_rated(
        &mut self,
        username: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let online = crate::state::handle(cx);
        if online.read(cx).busy_with_game() {
            crate::state::notice(cx, text::online::FINISH_OR_CANCEL_YOUR_GAME_BEFORE);
            return;
        }
        let username = username.to_string();
        online.update(cx, |online, cx| {
            let form = &mut online.form;
            let fits = can_play_online(form.minutes, form.increment, true);
            if !fits {
                form.minutes = 10.;
                form.increment = 0.;
            }
            form.correspondence = false;
            form.computer = false;
            form.color = ChallengeColor::Random;
            form.target = username;
            cx.notify();
        });
        self.sync_form(window, cx);
        online.update(cx, |online, cx| online.start(None, cx));
    }

    fn sync_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let form = &crate::state::handle(cx).read(cx).form;
        let held = (form.target.clone(), form.variant);
        if self.synced_form == held {
            return;
        }
        self.synced_form = held.clone();
        let (target, variant) = (held.0, SharedString::from(held.1.as_str()));
        if self.target.read(cx).value() != target {
            self.target
                .update(cx, |input, cx| input.set_value(target, window, cx));
        }
        if self.variant_select.read(cx).selected_value() != Some(&variant) {
            self.variant_select.update(cx, |select, cx| {
                select.set_selected_value(&variant, window, cx)
            });
        }
    }

    fn sync_accounts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let accounts = crate::accounts::handle(cx).read(cx);
        let choices = crate::accounts::account_choices(&accounts.connected());
        let active = accounts.active(cx).unwrap_or_default();
        crate::accounts::fill_account_select(&self.account_select, choices, &active, window, cx);
        cx.notify();
    }

    fn board_move(&mut self, uci: String, cx: &mut Context<Self>) {
        let settings = crate::settings::frontend(cx);
        let (confirm, every) = (settings.confirm_correspondence, settings.confirm_every_move);
        let online = crate::state::handle(cx);
        let held = {
            let online = online.read(cx);
            (every || confirm && online.correspondence()).then(|| Pending {
                game: online.id().to_string(),
                after: online.moves().len(),
                uci: uci.clone(),
            })
        };
        if held.is_some() {
            self.pending = held;
            self.redraw(cx);
            cx.notify();
        } else {
            online.update(cx, |online, cx| online.play(uci, cx));
        }
    }

    pub(crate) fn confirm_move(&mut self, cx: &mut Context<Self>) {
        let Some(pending) = self.pending.take() else {
            return;
        };
        crate::state::handle(cx).update(cx, |online, cx| online.play(pending.uci, cx));
        self.redraw(cx);
        cx.notify();
    }

    pub(crate) fn cancel_move(&mut self, cx: &mut Context<Self>) {
        if self.pending.take().is_some() {
            self.redraw(cx);
            cx.notify();
        }
    }

    pub(crate) fn pending(&self) -> Option<&Pending> {
        self.pending.as_ref()
    }

    fn redraw(&mut self, cx: &mut Context<Self>) {
        let (state, id) = {
            let online = cx.global::<OnlineHandle>().0.read(cx);
            if !matches!(
                online.phase(),
                Phase::Playing | Phase::Finished | Phase::Disconnected
            ) {
                self.pending = None;
                return;
            }
            let setup = online.setup().clone();
            let mut moves = online.moves();
            let mut ply = online.ply();
            let can_play = game::can_play(online);
            if self.pending.as_ref().is_some_and(|pending| {
                online.phase() != Phase::Playing
                    || !can_play
                    || pending.game != online.id()
                    || pending.after != moves.len()
                    || ply != moves.len()
            }) {
                self.pending = None;
            }
            let turn = kchess_ui_board::game::view::turn(
                kchess_ui_board::game::view::position_at(&setup, &moves, moves.len()).as_ref(),
            );
            let mut movable = (can_play && turn == online.color()).then_some(online.color());
            if let Some(pending) = &self.pending {
                moves.push(pending.uci.clone());
                ply = moves.len();
                movable = None;
            }
            let mut state = kchess_ui_board::game::view::board_state(
                &setup,
                &moves,
                ply,
                online.orientation(),
                movable,
            );
            let frontend = &crate::settings::frontend(cx);
            state.blindfold = frontend.blindfold && online.phase() == Phase::Playing;
            let premove = frontend.premove;
            if premove && can_play && self.pending.is_none() && !online.correspondence() {
                state.premove = Some(online.color());
            }
            (state, online.id().to_string())
        };
        self.board
            .update(cx, |board, cx| board.set_state(state, cx));
        if id != self.chat_game {
            self.chat_game = id;
            self.chat_read = 0;
        }
    }

    fn send_chat(&mut self, preset: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let typed = preset.is_none();
        let text = preset
            .map(str::to_string)
            .unwrap_or_else(|| self.chat_input.read(cx).value().to_string());
        if text.trim().is_empty() {
            return;
        }
        let sent = crate::state::handle(cx).update(cx, |online, cx| {
            online.send_chat(text, ChatRoom::Player, cx)
        });
        let input = self.chat_input.clone();
        cx.spawn_in(window, async move |_, cx| {
            if sent.await && typed {
                cx.update(|window, cx| {
                    input.update(cx, |input, cx| input.set_value("", window, cx))
                })
                .ok();
            }
        })
        .detach();
    }

    fn seeking(&self, online: &OnlineState, palette: &Palette) -> Div {
        let status = online
            .game()
            .status
            .as_ref()
            .map(text::said)
            .filter(|status| !status.is_empty())
            .unwrap_or_else(|| text::online::LOOKING_FOR_AN_OPPONENT.to_string());
        h_flex().flex_1().items_center().justify_center().child(
            widgets::card(palette)
                .w(px(420.))
                .items_center()
                .gap(space::M)
                .child(widgets::spinner(widgets::SpinnerSize::Page).color(palette.primary))
                .child(widgets::heading(status, palette))
                .when_some(online.sought(), |card, form| {
                    let label = Some(text::variant_named(form.variant).as_str());
                    card.child(widgets::hint(summary(form, label), palette))
                })
                .child(
                    Button::new("online-cancel")
                        .outline()
                        .icon(icon("x"))
                        .label(text::CANCEL)
                        .on_click(|_, _, cx| {
                            crate::state::handle(cx).update(cx, |online, cx| online.stop(cx))
                        }),
                ),
        )
    }
}

impl Render for OnlinePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let online_entity = cx.global::<OnlineHandle>().0.clone();
        let online = online_entity.read(cx);
        let connected = !crate::accounts::handle(cx).read(cx).connected().is_empty();
        if matches!(
            online.phase(),
            Phase::Playing | Phase::Finished | Phase::Disconnected
        ) && connected
        {
            return self.game_view(window, cx).into_any_element();
        }
        let body: AnyElement = if !connected {
            widgets::card(&palette)
                .child(
                    widgets::empty_state(
                        icon("globe"),
                        text::online::NO_LICHESS_ACCOUNT_CONNECTED,
                        text::online::PLAYING_PEOPLE_ONLINE_NEEDS_A_LICHESS,
                        &palette,
                    )
                    .child(
                        h_flex()
                            .justify_center()
                            .gap(space::S)
                            .mt(space::S)
                            .child(widgets::connect_lichess("online-connect", cx))
                            .child(
                                Button::new("online-computer")
                                    .outline()
                                    .label(text::PLAY_THE_COMPUTER)
                                    .on_click(|_, window, cx| {
                                        kchess_ui_nav::shell::open(Page::Computer, window, cx)
                                    }),
                            ),
                    ),
                )
                .into_any_element()
        } else if online.phase() == Phase::Seeking {
            self.seeking(online, &palette).into_any_element()
        } else {
            let form = self.form(online, cx, &palette);
            let lists = self.lists(cx, &palette);
            h_flex()
                .items_start()
                .flex_wrap()
                .gap(space::XL)
                .child(form)
                .child(lists)
                .into_any_element()
        };
        div()
            .id("online-page")
            .test_support()
            .track_focus(&self.focus)
            .size_full()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .min_h_full()
                    .gap(space::L)
                    .px(side_padding(window))
                    .pt(PAGE_TOP)
                    .pb(PAGE_BOTTOM)
                    .child(body),
            )
            .into_any_element()
    }
}

impl kchess_ui_nav::page::PageAction for game::LiveAction {
    fn info(&self) -> kchess_ui_nav::page::ActionInfo {
        use game::LiveAction;
        use kchess_ui_nav::page::{ActionInfo, ActionRole};
        let (id, label, glyph, keywords) = match self {
            LiveAction::Berserk => ("berserk", text::online::BERSERK, "flame", "arena half time"),
            LiveAction::Takeback => (
                "takeback",
                text::online::TAKEBACK,
                "undo-2",
                "undo take back",
            ),
            LiveAction::OfferDraw => ("draw", text::online::OFFER_DRAW, "handshake", "agree"),
            LiveAction::AddTime => (
                "add-time",
                text::online::N15_SECONDS,
                "timer",
                "give time opponent clock",
            ),
            LiveAction::Resign => ("resign", text::online::RESIGN, "flag", "give up"),
            LiveAction::Abort => ("abort", text::online::ABORT, "ban", "cancel"),
            LiveAction::Rematch => ("rematch", text::online::REMATCH, "repeat", "again"),
            LiveAction::NewOpponent => (
                "new-opponent",
                text::online::NEW_OPPONENT,
                "users",
                "seek again same time control",
            ),
            LiveAction::Analyse => (
                "analyse",
                text::online::ANALYSE,
                "microscope",
                "analysis review",
            ),
            LiveAction::NewGame => ("new-game", text::online::NEW_GAME, "plus", "another seek"),
            LiveAction::CancelSeek => (
                "cancel-seek",
                text::online::CANCEL_SEEK,
                "x",
                "stop waiting",
            ),
            LiveAction::Flip => return ActionInfo::flip("online:flip"),
            LiveAction::CopyPgn => {
                return ActionInfo::new(
                    "online:copy-pgn",
                    text::online::COPY_PGN,
                    "copy",
                    "game moves clipboard",
                )
                .role(ActionRole::Copy);
            }
        };
        let info = ActionInfo::new(format!("online:{id}"), label, glyph, keywords);
        match self {
            LiveAction::NewGame => info.role(ActionRole::New),
            _ => info,
        }
    }
}

fn shows_game(cx: &App) -> bool {
    let online = crate::state::handle(cx).read(cx);
    matches!(
        online.phase(),
        Phase::Playing | Phase::Finished | Phase::Disconnected
    ) && !crate::accounts::handle(cx).read(cx).connected().is_empty()
}

impl PageView for OnlinePage {
    const PAGE: Page = Page::Online;

    type Action = game::LiveAction;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        OnlinePage::new(window, cx)
    }

    fn follow(&mut self, link: Link, window: &mut Window, cx: &mut Context<Self>) {
        match link {
            Link::Challenge(id) => open_challenge(&id, window, cx),
            Link::ChallengePlayer(username) => self.challenge(&username, window, cx),
            Link::OnlineGame(id) => open_game(&id, cx),
            _ => {}
        }
    }

    fn shown(this: &Entity<Self>, again: bool, window: &mut Window, cx: &mut App) {
        if !again {
            this.update(cx, |online, cx| online.shown(cx));
        }
        window.defer(cx, game::connection_lost);
    }

    fn zen(&self, cx: &App) -> bool {
        shows_game(cx)
    }

    fn actions(&self, cx: &App) -> Vec<game::LiveAction> {
        game::live_actions(crate::state::handle(cx).read(cx))
    }

    fn act(_this: &Entity<Self>, action: game::LiveAction, window: &mut Window, cx: &mut App) {
        game::run_live_action(action, window, cx);
    }
}

fn open_game(id: &str, cx: &mut App) {
    let online = crate::state::handle(cx);
    let (shown, account) = {
        let online = online.read(cx);
        (
            online.id() == id && online.phase() == Phase::Playing,
            crate::accounts::handle(cx)
                .read(cx)
                .active(cx)
                .unwrap_or_default(),
        )
    };
    if !shown {
        let id = id.to_string();
        online.update(cx, |online, cx| online.open(&account, &id, cx));
    }
}

pub fn play(minutes: f64, increment: f64, rated: bool, window: &mut Window, cx: &mut App) {
    kchess_ui_nav::shell::open(Page::Online, window, cx);
    let online = crate::state::handle(cx);
    if online.read(cx).busy_with_game() {
        crate::state::notice(cx, text::online::FINISH_OR_CANCEL_YOUR_GAME_BEFORE);
        return;
    }
    online.update(cx, |online, cx| online.seek(minutes, increment, rated, cx));
}

pub fn show_challenge(id: &str, window: &mut Window, cx: &mut App) {
    kchess_ui_nav::link::follow(Link::Challenge(id.to_string()), window, cx);
}

fn open_challenge(id: &str, window: &mut Window, cx: &mut App) {
    use kchess_contracts::calls;
    use kchess_contracts::check::{GameId, Username};
    use kchess_contracts::types::Reply;
    let Some(account) = crate::accounts::handle(cx)
        .read(cx)
        .active(cx)
        .filter(|account| !account.is_empty())
    else {
        return;
    };
    let call = cx
        .global::<kchess_ui_app::core::AppCore>()
        .request(calls::build(|| {
            Ok(calls::ShowChallenge {
                account: Username::new(account.clone())?,
                id: GameId::new(id.to_string())?,
            })
        }));
    window
        .spawn(cx, async move |cx| {
            let answer = call.await;
            cx.update(|window, cx| match answer {
                Ok(Reply::Done(challenge)) => crate::state::handle(cx).update(cx, |online, cx| {
                    online.open_challenge(challenge);
                    cx.notify();
                }),
                Ok(Reply::NeedsReconnect) => ask_reconnect(account, window, cx),
                Err(cause) => {
                    crate::state::notice(cx, kchess_ui_app::loading::failure("online-game", &cause))
                }
            })
            .ok();
        })
        .detach();
}

fn ask_reconnect(account: String, window: &mut Window, cx: &mut App) {
    widgets::ask_connect(
        window,
        cx,
        text::online::connect_again(&account),
        text::online::LICHESS_NEEDS_A_NEW_PERMISSION_TO,
        (text::online::RECONNECT, text::online::CLOSE.as_str()),
    );
}

pub fn challenge_rated(username: &str, rated: bool, window: &mut Window, cx: &mut App) {
    let username = username.to_string();
    kchess_ui_nav::shell::show::<OnlinePage>(window, cx, move |page, window, cx| {
        page.challenge_rated(&username, rated, window, cx)
    });
}

fn set_form(
    change: fn(&mut crate::state::Form, f64),
    value: f64,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
        crate::state::handle(cx).update(cx, |online, cx| {
            change(&mut online.form, value);
            cx.notify();
        });
    }
}

#[cfg(test)]
mod tests;
