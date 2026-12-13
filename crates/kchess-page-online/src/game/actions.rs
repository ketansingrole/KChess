use super::*;
use kchess_ui::space;
use kchess_ui::text;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum LiveAction {
    Berserk,
    Takeback,
    OfferDraw,
    AddTime,
    Resign,
    Abort,
    Rematch,
    NewOpponent,
    Analyse,
    NewGame,
    CancelSeek,
    Flip,
    CopyPgn,
}

pub(crate) fn live_actions(online: &OnlineState) -> Vec<LiveAction> {
    match online.phase() {
        Phase::Playing => playing_actions(online),
        Phase::Seeking => vec![LiveAction::CancelSeek],
        Phase::Finished => {
            let model = online.model();
            let mut actions = Vec::new();
            let tournament = !model.online_tournament.is_empty();
            if model.last_game.is_some() && !tournament && !online.busy {
                actions.push(LiveAction::Rematch);
                if online.new_opponent_form().is_some() {
                    actions.push(LiveAction::NewOpponent);
                }
            }
            actions.push(LiveAction::Analyse);
            actions.extend([LiveAction::NewGame, LiveAction::Flip, LiveAction::CopyPgn]);
            actions
        }
        _ => Vec::new(),
    }
}

fn playing_actions(online: &OnlineState) -> Vec<LiveAction> {
    let model = online.model();
    let both_sides_moved = view::sans(online.setup(), &online.moves()).len() >= 2;
    let berserk = !model.online_tournament.is_empty()
        && model.online_clock_config.is_some()
        && !model.berserked
        && model.own_moves() == 0;
    let mut actions = Vec::new();
    if berserk {
        actions.push(LiveAction::Berserk);
    }
    if both_sides_moved && model.takeback_offer == Offer::None {
        actions.push(LiveAction::Takeback);
    }
    if both_sides_moved && model.draw_offer == Offer::None {
        actions.push(LiveAction::OfferDraw);
    }
    if !online.correspondence()
        && !model.opponent_id.is_empty()
        && model.online_clock_config.is_some()
        && model.online_tournament.is_empty()
    {
        actions.push(LiveAction::AddTime);
    }
    actions.push(if both_sides_moved {
        LiveAction::Resign
    } else {
        LiveAction::Abort
    });
    actions.push(LiveAction::Flip);
    actions
}

pub(crate) fn run_live_action(action: LiveAction, window: &mut Window, cx: &mut App) {
    let online = crate::state::handle(cx);
    if !live_actions(online.read(cx)).contains(&action) {
        return;
    }
    let name = match action {
        LiveAction::Resign => return ask_resign(window, cx),
        LiveAction::OfferDraw => return ask_draw(window, cx),
        LiveAction::Analyse => return analyse(window, cx),
        LiveAction::Rematch => return online.update(cx, |online, cx| online.rematch(cx)),
        LiveAction::NewOpponent => {
            return online.update(cx, |online, cx| online.new_opponent(cx));
        }
        LiveAction::NewGame | LiveAction::CancelSeek => {
            return online.update(cx, |online, cx| online.stop(cx));
        }
        LiveAction::Flip => return flip(cx),
        LiveAction::CopyPgn => {
            let game = game_export(online.read(cx));
            return crate::export::copy_pgn(&game, window, cx);
        }
        LiveAction::Berserk => OnlineAction::Berserk,
        LiveAction::Takeback => OnlineAction::Takeback,
        LiveAction::AddTime => OnlineAction::AddTime,
        LiveAction::Abort => OnlineAction::Abort,
    };
    online.update(cx, |online, cx| online.action(name, cx));
}

pub(super) fn flip(cx: &mut App) {
    crate::state::handle(cx).update(cx, |online, cx| {
        online.flipped = !online.flipped;
        cx.notify();
    });
}

fn ask_resign(window: &mut Window, cx: &mut App) {
    crate::widgets::confirm_danger(
        window,
        cx,
        text::online::RESIGN_THIS_GAME,
        text::online::YOUR_OPPONENT_WILL_BE_AWARDED_THE,
        text::online::RESIGN,
        |_, cx| {
            crate::state::handle(cx)
                .update(cx, |online, cx| online.action(OnlineAction::Resign, cx));
        },
    );
}

fn ask_draw(window: &mut Window, cx: &mut App) {
    crate::widgets::confirm(
        window,
        cx,
        gpui_kit::component::button::ButtonVariant::Primary,
        text::online::OFFER_A_DRAW,
        text::online::YOUR_OPPONENT_CAN_ACCEPT_OR_DECLINE,
        (text::online::OFFER_DRAW, text::CANCEL),
        |_, cx| {
            crate::state::handle(cx)
                .update(cx, |online, cx| online.action(OnlineAction::OfferDraw, cx));
        },
    );
}

fn action_button(id: &'static str) -> Button {
    // gpui-lints: allow(unnamed_button) each caller gives it its label
    Button::new(id).flex_1().min_w(px(120.))
}

impl OnlinePage {
    pub(super) fn actions(&self, online: &OnlineState, model: &Model, cx: &App) -> Div {
        let playing = online.phase() == Phase::Playing;
        let finished = online.phase() == Phase::Finished;
        let live = live_actions(online);
        let tournament = model.online_tournament.clone();
        let last_game = model.last_game.is_some();
        if playing {
            live_row(online, &live)
        } else {
            let export = finished.then(|| game_export(online));
            h_flex()
                .flex_wrap()
                .justify_center()
                .gap(space::S)
                .when(live.contains(&LiveAction::Rematch), |row| {
                    row.child(
                        action_button("online-rematch")
                            .primary()
                            .icon(icon("repeat"))
                            .label(text::online::REMATCH)
                            .on_click(|_, _, cx| {
                                crate::state::handle(cx).update(cx, |online, cx| online.rematch(cx))
                            }),
                    )
                })
                .when(live.contains(&LiveAction::NewOpponent), |row| {
                    row.child(
                        action_button("online-new-opponent")
                            .outline()
                            .icon(icon("users"))
                            .label(text::online::NEW_OPPONENT)
                            .on_click(|_, _, cx| {
                                crate::state::handle(cx)
                                    .update(cx, |online, cx| online.new_opponent(cx))
                            }),
                    )
                })
                .when(live.contains(&LiveAction::Analyse), |row| {
                    row.child(
                        action_button("online-analyse")
                            .outline()
                            .icon(icon("microscope"))
                            .label(text::online::ANALYSE)
                            .on_click(|_, window, cx| analyse(window, cx)),
                    )
                })
                .children(export.map(|export| {
                    crate::export::export_menu(
                        "online-export",
                        &self.exporter,
                        export,
                        Anchor::BottomLeft,
                        true,
                        cx,
                    )
                }))
                .when(finished && !tournament.is_empty(), |row| {
                    let tournament = tournament.clone();
                    row.child(
                        action_button("online-tournament")
                            .outline()
                            .icon(icon("trophy"))
                            .label(text::online::TOURNAMENT)
                            .on_click(move |_, window, cx| {
                                follow(Link::TournamentById(tournament.clone()), window, cx)
                            }),
                    )
                })
                .child(
                    action_button("online-new")
                        .when(last_game, |button| button.outline())
                        .when(!last_game, |button| button.primary())
                        .icon(icon("plus"))
                        .label(text::online::NEW_GAME)
                        .on_click(|_, _, cx| {
                            crate::state::handle(cx).update(cx, |online, cx| online.stop(cx))
                        }),
                )
        }
    }
}

fn game_export(online: &OnlineState) -> PlayedGame {
    let model = online.model();
    let setup = online.setup();
    let me = online.account().to_string();
    let opponent = model.online_opponent.english();
    let (white, black) = if online.color() == Color::White {
        (me, opponent)
    } else {
        (opponent, me)
    };
    PlayedGame {
        ply: Some(online.ply()),
        result: model.online_result.and_then(GameResult::outcome),
        player: Some(online.color()),
        lichess_id: Some(online.id().to_string()).filter(|id| !id.is_empty()),
        account: Some(model.online_account.clone()),
        ..PlayedGame::new(
            setup.clone(),
            online.moves(),
            online.orientation(),
            white,
            black,
        )
    }
}

fn analyse(window: &mut Window, cx: &mut App) {
    let online = crate::state::handle(cx).read(cx);
    let model = online.model();
    let color = online.color();
    let opponent = text::said(&model.online_opponent);
    let opponent = opponent.as_str();
    let (white, black) = if color == Color::White {
        (text::online::YOU.as_str(), opponent)
    } else {
        (opponent, text::online::YOU.as_str())
    };
    let game = PlayedGame {
        ply: Some(online.ply()),
        player: Some(color),
        lichess_id: Some(model.online_id.clone()),
        account: Some(model.online_account.clone()),
        ..PlayedGame::new(online.setup().clone(), online.moves(), color, white, black)
    };
    kchess_ui_board::analysis::open(
        kchess_ui_board::analysis::Open::Played { game, review: true },
        window,
        cx,
    );
}

fn live_row(online: &OnlineState, live: &[LiveAction]) -> Div {
    h_flex()
        .flex_wrap()
        .justify_center()
        .gap(space::S)
        .when(live.contains(&LiveAction::Berserk), |row| {
            row.child(
                action_button("online-berserk")
                    .warning()
                    .icon(icon("flame"))
                    .label(text::online::BERSERK)
                    .on_click(action(OnlineAction::Berserk)),
            )
        })
        .child(
            action_button("online-takeback")
                .outline()
                .icon(icon("undo-2"))
                .label(text::online::TAKEBACK)
                .disabled(!live.contains(&LiveAction::Takeback))
                .on_click(action(OnlineAction::Takeback)),
        )
        .child(
            action_button("online-draw")
                .outline()
                .icon(icon("handshake"))
                .label(text::online::OFFER_DRAW)
                .disabled(!live.contains(&LiveAction::OfferDraw))
                .on_click(|_, window, cx| ask_draw(window, cx)),
        )
        .when(live.contains(&LiveAction::AddTime), |row| {
            row.child(
                action_button("online-add-time")
                    .outline()
                    .icon(icon("timer"))
                    .label(text::online::N15_SECONDS)
                    .on_click(action(OnlineAction::AddTime)),
            )
        })
        .child(if live.contains(&LiveAction::Resign) {
            action_button("online-resign")
                .outline()
                .danger()
                .icon(icon("flag"))
                .label(text::online::RESIGN)
                .on_click(|_, window, cx| ask_resign(window, cx))
        } else {
            action_button("online-abort")
                .outline()
                .danger()
                .icon(icon("ban"))
                .label(text::online::ABORT)
                .on_click(action(OnlineAction::Abort))
        })
        .when(online.correspondence(), |row| {
            row.child(
                action_button("online-close")
                    .ghost()
                    .icon(icon("x"))
                    .label(text::online::CLOSE_GAME)
                    .on_click(|_, _, cx| {
                        crate::state::handle(cx).update(cx, |online, cx| online.stop(cx))
                    }),
            )
        })
}
