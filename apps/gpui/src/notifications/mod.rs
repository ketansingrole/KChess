pub(crate) mod centre;
mod move_reply;
#[cfg(all(windows, not(test)))]
mod windows_shortcuts;

use crate::background::in_window;
#[cfg(target_os = "macos")]
use crate::log::ResultExt as _;
use gpui_kit::App;
use kchess_contracts::types::{NotificationKind, NotificationLink, SettingsFields};
use kchess_ui::notice::PushNotice as _;
use kchess_ui::text;
use kchess_ui_app::notifications::Announcement;

use crate::pages::Page;

pub(crate) fn init(cx: &mut App) {
    gpui_kit::component::Theme::global_mut(cx)
        .notification
        .placement = gpui_kit::Anchor::BottomRight;
    kchess_ui_app::notifications::set_announcer(announce, cx);
    if through_gpui() {
        identify(cx);
        #[cfg(all(windows, not(test)))]
        windows_shortcuts::stamp(APP_ID);
    }
}

fn through_gpui() -> bool {
    if cfg!(test) {
        return true;
    }
    #[cfg(target_os = "macos")]
    {
        bundled()
    }
    #[cfg(not(target_os = "macos"))]
    {
        cfg!(any(windows, target_os = "linux", target_os = "freebsd"))
    }
}

#[cfg(target_os = "macos")]
fn bundled() -> bool {
    static BUNDLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *BUNDLED.get_or_init(|| {
        objc2_foundation::NSBundle::mainBundle()
            .bundleIdentifier()
            .is_some()
    })
}

pub(crate) const APP_ID: &str = "com.kchess.app";

pub(crate) fn identify(cx: &mut App) {
    cx.set_app_identity(APP_ID, text::app::KCHESS.as_str());
    cx.on_system_notification_response(|response, cx| {
        open_from(&response.tag, response.action_id.as_deref(), cx)
    });
}

fn open_from(tag: &str, action: Option<&str>, cx: &mut App) {
    if let Some(id) = tag.strip_prefix(CHALLENGE_TAG) {
        return answer_challenge(id, action, cx);
    }
    if let Some(game) = tag.strip_prefix(MOVE_TAG) {
        return answer_move(game, action, cx);
    }
    if let Some(game) = tag.strip_prefix(CONFIRM_TAG) {
        return confirm_move(tag, game, action, cx);
    }
    if let Some(place) = tag.strip_prefix(BROADCAST_TAG) {
        return open_broadcast_round(place, cx);
    }
    if let Some(game) = tag.strip_prefix(FOLLOWING_TAG) {
        let game = game.to_string();
        return in_window(cx, move |window, cx| {
            crate::pages::watch::watch_game(&game, window, cx)
        });
    }
    show_page(NotificationKind::from_key(tag).and_then(game_page), cx);
}

fn show_page(page: Option<Page>, cx: &mut App) {
    crate::background::show_window(page, cx);
}

const BROADCAST_TAG: &str = "broadcast:";

pub(crate) fn alert_on_broadcasts(cx: &mut App) {
    let events = cx.global::<crate::core::AppCore>().events.clone();
    cx.subscribe(&events, |_, event: &crate::core::ClientEvent, cx| {
        if let crate::core::ClientEvent::Event(
            kchess_contracts::CoreEvent::BroadcastRoundStarted(started),
        ) = event
        {
            broadcast_round(started, cx);
        }
    })
    .detach();
}

pub(crate) fn broadcast_round(
    started: &kchess_contracts::types::BroadcastRoundStarted,
    cx: &mut App,
) -> Outcome {
    let tag = format!("{BROADCAST_TAG}{}/{}", started.tour_id, started.round_id);
    let announcement = Announcement {
        kind: NotificationKind::Broadcast,
        title: started.tour_name.clone(),
        body: text::app::has_started(&started.round_name),
        link: NotificationLink::BroadcastRound {
            round: started.round_id.clone(),
            game: String::new(),
        },
        key: Some(tag.clone()),
    };
    alert(announcement, Some((tag, Vec::new())), cx)
}

fn open_broadcast_round(place: &str, cx: &mut App) {
    let Some((_, round)) = place.split_once('/') else {
        return show_page(Some(Page::Watch), cx);
    };
    let round = round.to_string();
    in_window(cx, move |window, cx| {
        let link = kchess_domain::links::BroadcastLink::Round {
            round,
            game: String::new(),
        };
        crate::pages::watch::open_broadcast(link, window, cx);
    });
}

const FOLLOWING_TAG: &str = "following:";

pub(crate) fn alert_on_following(cx: &mut App) {
    let events = cx.global::<crate::core::AppCore>().events.clone();
    cx.subscribe(&events, |_, event: &crate::core::ClientEvent, cx| {
        if let crate::core::ClientEvent::Event(kchess_contracts::CoreEvent::FollowedGameStarted(
            started,
        )) = event
        {
            followed_game(started, cx);
        }
    })
    .detach();
}

pub(crate) fn followed_game(
    started: &kchess_contracts::types::FollowedGameStarted,
    cx: &mut App,
) -> Outcome {
    let tag = format!("{FOLLOWING_TAG}{}", started.game_id);
    let announcement = Announcement {
        kind: NotificationKind::Following,
        title: text::app::started_a_game(&started.username),
        body: String::new(),
        link: NotificationLink::Watch {
            game: started.game_id.clone(),
        },
        key: Some(tag.clone()),
    };
    alert(
        announcement,
        Some((tag, vec![button("watch", text::PAGE_WATCH.as_str())])),
        cx,
    )
}

const CHALLENGE_TAG: &str = "challenge:";

pub(crate) fn answer_challenge(id: &str, action: Option<&str>, cx: &mut App) {
    let online = crate::online::handle(cx);
    let challenge = online
        .read(cx)
        .challenges
        .iter()
        .find(|challenge| challenge.id == id)
        .cloned();
    match (action, challenge) {
        (Some("decline"), Some(challenge)) => {
            online.update(cx, |online, cx| {
                online.decline(
                    &challenge,
                    kchess_contracts::types::DeclineReason::Generic,
                    cx,
                )
            });
        }
        (Some("accept"), Some(challenge)) => {
            show_page(Some(Page::Online), cx);
            online.update(cx, |online, cx| online.accept(&challenge, cx).detach());
        }
        _ => show_page(Some(Page::Online), cx),
    }
}

const MOVE_TAG: &str = "move:";
const CONFIRM_TAG: &str = "confirm:";
const MOVE_INPUT: &str = "input:move";

fn move_actions() -> Vec<gpui_kit::SystemNotificationAction> {
    vec![
        button(MOVE_INPUT, text::app::PLAY_YOUR_MOVE_SUCH_AS_NF3.as_str()),
        button("open", text::app::GO_TO_BOARD.as_str()),
    ]
}

pub(crate) fn your_move(game: &kchess_contracts::types::OngoingGame, cx: &mut App) -> Outcome {
    let account = &game.account;
    let id = &game.game_id;
    let opponent = &game.opponent.name;
    let announcement = Announcement {
        kind: NotificationKind::OpponentMove,
        title: text::app::your_move_against_2(opponent),
        body: text::app::correspondence_game(account),
        link: NotificationLink::Correspondence {
            account: account.clone(),
            game: id.clone(),
        },
        key: None,
    };
    alert(
        announcement,
        Some((format!("{MOVE_TAG}{account}/{id}"), move_actions())),
        cx,
    )
}

pub(crate) fn open_game(game: &str, cx: &mut App) {
    show_page(Some(Page::Online), cx);
    if let Some((account, id)) = game.split_once('/') {
        let (account, id) = (account.to_string(), id.to_string());
        crate::online::handle(cx).update(cx, |online, cx| online.open(&account, &id, cx));
    }
}

fn answer_move(game: &str, action: Option<&str>, cx: &mut App) {
    let typed = action
        .and_then(|action| action.strip_prefix(MOVE_INPUT))
        .and_then(|rest| rest.strip_prefix('\n'))
        .map(str::trim)
        .filter(|text| !text.is_empty());
    let Some(text) = typed else {
        return open_game(game, cx);
    };
    let id = game.split_once('/').map_or("", |(_, id)| id);
    let listed = crate::online::handle(cx)
        .read(cx)
        .ongoing
        .iter()
        .find(|listed| listed.game_id == id)
        .cloned();
    let Some(listed) = listed.filter(|listed| listed.is_my_turn) else {
        return post_tagged(
            format!("{MOVE_TAG}{game}"),
            text::app::THAT_GAME_HAS_MOVED_ON.as_str(),
            text::app::OPEN_IT_TO_SEE_WHERE_IT.as_str(),
            vec![button("open", text::app::GO_TO_BOARD.as_str())],
            false,
            cx,
        );
    };
    match move_reply::read(&listed, text) {
        Some(reply) => {
            let turn = move_reply::turn(&reply, cx);
            let game = game.to_string();
            cx.spawn(async move |cx| {
                let turn = turn.await;
                cx.update(|cx| confirm_reply(&game, reply, turn, cx));
            })
            .detach();
        }
        None => post_tagged(
            format!("{MOVE_TAG}{game}"),
            &text::app::is_not_a_legal_move(text),
            &text::app::your_move_against(&listed.opponent.name),
            move_actions(),
            false,
            cx,
        ),
    }
}

fn confirm_reply(
    game: &str,
    mut reply: move_reply::Reply,
    turn: Result<u32, String>,
    cx: &mut App,
) {
    let plies = match turn {
        Ok(plies) => plies,
        Err(why) => {
            return post_tagged(
                format!("{MOVE_TAG}{game}"),
                &text::app::was_not_played(&reply.san),
                &why,
                vec![button("open", text::app::GO_TO_BOARD.as_str())],
                false,
                cx,
            );
        }
    };
    reply.plies = plies;
    let tag = format!("{CONFIRM_TAG}{game}");
    let (title, body) = (
        text::app::play_against(&reply.san, &reply.opponent),
        text::app::correspondence_game(&reply.account),
    );
    let play = button("play", &text::app::play(&reply.san));
    move_reply::hold(&tag, reply, cx);
    post_tagged(
        tag,
        &title,
        &body,
        vec![play, button("cancel", text::CANCEL.as_str())],
        false,
        cx,
    );
}

fn confirm_move(tag: &str, game: &str, action: Option<&str>, cx: &mut App) {
    match action {
        Some("play") => {
            let Some(reply) = move_reply::take(tag, cx) else {
                return;
            };
            let sending = move_reply::send(&reply, cx);
            let tag = tag.to_string();
            cx.spawn(async move |cx| {
                let answer = sending.await;
                cx.update(|cx| {
                    let body = text::app::correspondence_game(&reply.account);
                    match answer {
                        Ok(_) => {
                            post_tagged(
                                tag,
                                &text::app::played_against(&reply.san, &reply.opponent),
                                &body,
                                Vec::new(),
                                false,
                                cx,
                            );
                            crate::online::handle(cx)
                                .update(cx, |online, cx| online.refresh_ongoing(cx));
                        }
                        Err(why) => post_tagged(
                            tag,
                            &text::app::was_not_played(&reply.san),
                            &why,
                            vec![button("open", text::app::GO_TO_BOARD.as_str())],
                            false,
                            cx,
                        ),
                    }
                });
            })
            .detach();
        }
        Some("cancel") => {
            move_reply::take(tag, cx);
            cx.dismiss_system_notification(tag).detach();
        }
        _ => open_game(game, cx),
    }
}

fn post_tagged(
    tag: String,
    title: &str,
    body: &str,
    actions: Vec<gpui_kit::SystemNotificationAction>,
    sound: bool,
    cx: &mut App,
) {
    cx.show_system_notification(gpui_kit::SystemNotification {
        tag: tag.into(),
        title: title.to_string().into(),
        body: body.to_string().into(),
        actions,
    });
    if sound {
        crate::sound::play(crate::sound::Sound::GenericNotify, cx);
    }
}

fn button(id: &str, label: &str) -> gpui_kit::SystemNotificationAction {
    gpui_kit::SystemNotificationAction {
        id: id.to_string().into(),
        label: label.to_string().into(),
    }
}

pub(crate) fn post(kind: NotificationKind, title: &str, body: &str, sound: bool, cx: &mut App) {
    let actions = game_page(kind)
        .map(|_| button("open", text::app::GO_TO_BOARD.as_str()))
        .into_iter()
        .collect();
    post_tagged(kind.as_str().to_string(), title, body, actions, sound, cx);
}

pub(crate) fn challenge(id: &str, title: &str, body: &str, cx: &mut App) -> Outcome {
    let tag = format!("{CHALLENGE_TAG}{id}");
    let actions = vec![
        button("accept", text::app::ACCEPT.as_str()),
        button("decline", text::app::DECLINE.as_str()),
    ];
    let announcement = Announcement {
        kind: NotificationKind::Challenge,
        title: title.to_string(),
        body: body.to_string(),
        link: NotificationLink::Challenge { id: id.to_string() },
        key: Some(tag.clone()),
    };
    alert(announcement, Some((tag, actions)), cx)
}

pub(crate) use kchess_ui_app::notifications::Outcome;

fn kind_switched_on(settings: &SettingsFields, kind: NotificationKind) -> bool {
    let core = &settings.frontend;
    match kind {
        NotificationKind::OpponentMove => core.notify_opponent_move,
        NotificationKind::LowTime => core.notify_low_time,
        NotificationKind::GameEvents => core.notify_game_events,
        NotificationKind::ComputerMove => core.notify_computer_move,
        NotificationKind::Challenge => core.notify_challenges,
        NotificationKind::Following => core.notify_following,
        NotificationKind::Broadcast | NotificationKind::Test => true,
    }
}

fn link_of(kind: NotificationKind) -> NotificationLink {
    match game_page(kind) {
        Some(Page::Online) => NotificationLink::LiveGame,
        Some(Page::Computer) => NotificationLink::ComputerGame,
        _ => NotificationLink::None,
    }
}

fn game_page(kind: NotificationKind) -> Option<Page> {
    match kind {
        NotificationKind::OpponentMove
        | NotificationKind::LowTime
        | NotificationKind::GameEvents => Some(Page::Online),
        NotificationKind::ComputerMove => Some(Page::Computer),
        NotificationKind::Challenge
        | NotificationKind::Broadcast
        | NotificationKind::Following
        | NotificationKind::Test => None,
    }
}

pub(crate) fn decide(
    settings: &SettingsFields,
    kind: NotificationKind,
    away: bool,
    page: Page,
) -> Outcome {
    let core = &settings.frontend;
    if !core.notifications_enabled {
        return Outcome::Disabled;
    }
    if kind != NotificationKind::Test {
        if !kind_switched_on(settings, kind) {
            return Outcome::CategoryOff;
        }
        if !(if away {
            core.notify_background
        } else {
            core.notify_active
        }) {
            return Outcome::WindowState;
        }
        if !away && game_page(kind) == Some(page) {
            return Outcome::Redundant;
        }
    }
    if away {
        Outcome::System
    } else {
        Outcome::InApp
    }
}

#[cfg(target_os = "macos")]
fn sender() -> String {
    static SENDER: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SENDER
        .get_or_init(|| {
            objc2_foundation::NSBundle::mainBundle()
                .bundleIdentifier()
                .map(|id| id.to_string())
                .unwrap_or_else(|| DEV_SENDER.to_string())
        })
        .clone()
}

#[cfg(target_os = "macos")]
const DEV_SENDER: &str = "com.kchess.app.dev";

pub(crate) fn still_running(title: &str, body: &str, cx: &mut App) -> bool {
    let Some(frontend) = cx
        .try_global::<crate::settings::SettingsHandle>()
        .map(|settings| settings.0.read(cx).settings.frontend.clone())
    else {
        return false;
    };
    if !frontend.notifications_enabled || !crate::core::alerts_here(cx) {
        return false;
    }
    if through_gpui() {
        post_tagged(RUNNING_TAG.to_string(), title, body, Vec::new(), false, cx);
    } else {
        post_library(title, body, false);
    }
    true
}

const RUNNING_TAG: &str = "running";

pub(crate) fn desktop(kind: NotificationKind, title: &str, body: &str, cx: &mut App) -> Outcome {
    announce(
        Announcement {
            kind,
            title: title.to_string(),
            body: body.to_string(),
            link: link_of(kind),
            key: None,
        },
        cx,
    )
}

pub(crate) fn announce(announcement: Announcement, cx: &mut App) -> Outcome {
    alert(announcement, None, cx)
}

fn alert(
    announcement: Announcement,
    tagged: Option<(String, Vec<gpui_kit::SystemNotificationAction>)>,
    cx: &mut App,
) -> Outcome {
    let kind = announcement.kind;
    let (title, body) = (announcement.title.as_str(), announcement.body.as_str());
    let Some(settings) = cx
        .try_global::<crate::settings::SettingsHandle>()
        .map(|settings| settings.0.read(cx).settings.clone())
    else {
        return Outcome::Disabled;
    };
    let away = cx.active_window().is_none();
    let page = crate::shell::current_page(cx).unwrap_or(Page::Dashboard);
    if !crate::core::alerts_here(cx) {
        return Outcome::WindowState;
    }
    let outcome = decide(&settings, kind, away, page);
    match outcome {
        Outcome::InApp => in_app(&announcement.link, title, body, cx),
        Outcome::System if through_gpui() => {
            let sound = settings.frontend.notify_sound;
            match tagged {
                Some((tag, actions)) => post_tagged(tag, title, body, actions, sound, cx),
                None => post(kind, title, body, sound, cx),
            }
        }
        Outcome::System => post_library(title, body, settings.frontend.notify_sound),
        _ => {}
    }
    if let Some(read) = kept_read(kind, outcome, away) {
        centre::record(kchess_ui_app::notifications::input(announcement, read), cx);
    }
    outcome
}

fn in_app(link: &NotificationLink, title: &str, body: &str, cx: &mut App) {
    let text = if body.is_empty() {
        title.to_string()
    } else {
        format!("{title}\n{body}")
    };
    let NotificationLink::Watch { game } = link else {
        return crate::online::notice(cx, text);
    };
    let Some(window) = kchess_ui_app::main_window::active_or_main(cx) else {
        return;
    };
    let game = game.clone();
    let note = kchess_ui::notice::Notice::new().title(text);
    let note = crate::widgets::action_notification(
        note,
        WATCH,
        text::PAGE_WATCH.as_str(),
        move |window, cx| crate::pages::watch::watch_game(&game, window, cx),
    );
    window
        .update(cx, |_, window, cx| window.push_notice(note, cx))
        .ok();
}

pub(crate) const WATCH: &str = "notification-watch";

fn post_library(title: &str, body: &str, sound: bool) {
    let (title, body) = (title.to_string(), body.to_string());
    std::thread::spawn(move || {
        #[cfg(target_os = "macos")]
        {
            static SENDER: std::sync::Once = std::sync::Once::new();
            SENDER.call_once(|| {
                notify_rust::set_application(&sender()).warn_on_err();
            });
        }
        let mut notification = notify_rust::Notification::new();
        notification.summary(&title).body(&body);
        if sound {
            notification.sound_name("default");
        }
        if let Err(cause) = notification.show() {
            crate::log::write(
                kchess_contracts::Level::Warn,
                "notify",
                &format!("Notification failed: {cause}"),
            );
        }
    });
}

fn kept_read(kind: NotificationKind, outcome: Outcome, away: bool) -> Option<bool> {
    if kind == NotificationKind::Test {
        return None;
    }
    match outcome {
        Outcome::InApp => Some(true),
        Outcome::System => Some(false),
        Outcome::WindowState if away => Some(false),
        _ => None,
    }
}
