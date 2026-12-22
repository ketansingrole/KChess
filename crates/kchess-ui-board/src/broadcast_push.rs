use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::component::{Disableable as _, WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::{LichessId, PgnText, Username};
use kchess_contracts::types::{MyBroadcastRound, Reply};
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::icon;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::space;
use kchess_ui::text;

use crate::core::AppCore;
use crate::loading::Loading;
use crate::theme::Palette;
use crate::widgets::{self, Choice};
pub fn open(
    account: String,
    round: Option<String>,
    pgn: Option<String>,
    window: &mut Window,
    cx: &mut App,
) {
    let dialog = cx.new(|cx| PushDialog::new(account, round, pgn, window, cx));
    widgets::open_dialog(window, cx, move |dialog_box, _, _| {
        dialog_box
            .title(text::board::SEND_TO_A_BROADCAST)
            .w(DialogSize::Medium)
            .child(dialog.clone())
    });
}
fn open_rounds(rounds: &[MyBroadcastRound]) -> Vec<Choice> {
    rounds
        .iter()
        .filter(|round| round.writeable && !round.finished)
        .map(|round| {
            Choice::new(
                round.round_id.clone(),
                format!("{} · {}", round.tour_name, round.round_name),
            )
        })
        .collect()
}

pub(crate) struct PushDialog {
    account: String,
    round: Option<String>,
    rounds: Option<Entity<SelectState<Vec<Choice>>>>,
    none_open: bool,
    reading: Loading,
    pgn: Entity<TextareaState>,
    sending: Loading,
    _subscriptions: Vec<Subscription>,
}

impl PushDialog {
    fn new(
        account: String,
        round: Option<String>,
        pgn: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let pgn = cx.new(|cx| {
            let state = TextareaState::new(window, cx).rows(8).placeholder("PGN");
            match pgn {
                Some(pgn) => state.default_value(pgn),
                None => state,
            }
        });
        let subscriptions = vec![cx.observe(&pgn, |_, _, cx| cx.notify())];
        let mut dialog = PushDialog {
            account,
            round,
            rounds: None,
            none_open: false,
            reading: Loading::default(),
            pgn,
            sending: Loading::default(),
            _subscriptions: subscriptions,
        };
        if dialog.round.is_none() {
            dialog.read_rounds(window, cx);
        }
        dialog
    }

    fn read_rounds(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let turn = self.reading.start();
        let read = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::MyBroadcastRounds {
                account: Username::new(self.account.clone())?,
            })
        }));
        let task = cx.spawn_in(window, async move |this, cx| {
            let answer = read.await;
            this.update_in(cx, |this, window, cx| {
                if !this.reading.settle_reply(turn, "watch", &answer) {
                    return;
                }
                if let Ok(Reply::Done(rounds)) = answer {
                    let choices = open_rounds(&rounds);
                    this.none_open = choices.is_empty();
                    let first = choices.first().map(|choice| choice.value.clone());
                    let select = cx.new(|cx| SelectState::new(choices, None, window, cx));
                    if let Some(first) = first {
                        select.update(cx, |select, cx| {
                            select.set_selected_value(&first, window, cx)
                        });
                    }
                    this._subscriptions
                        .push(cx.observe(&select, |_, _, cx| cx.notify()));
                    this.rounds = Some(select);
                }
                cx.notify();
            })
            .ok();
        });
        self.reading.hold(task);
    }
    fn target(&self, cx: &App) -> Option<String> {
        self.round.clone().or_else(|| {
            self.rounds
                .as_ref()?
                .read(cx)
                .selected_value()
                .map(|round| round.to_string())
        })
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pgn = self.pgn.read(cx).value().trim().to_string();
        let Some(round) = self.target(cx) else {
            return;
        };
        if pgn.is_empty() || self.sending.busy() {
            return;
        }
        let turn = self.sending.start();
        cx.notify();
        let send = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::PushBroadcastRound {
                account: Username::new(self.account.clone())?,
                round_id: LichessId::new(round)?,
                pgn: PgnText::new(pgn)?,
            })
        }));
        cx.spawn_in(window, async move |this, cx| {
            let answer = send.await;
            this.update_in(cx, |this, window, cx| {
                if !this.sending.settle_reply(turn, "watch", &answer) {
                    return;
                }
                let games = |count: u32| text::games_count(text::Count::of(count as f64));
                match answer {
                    Ok(Reply::Done(pushed)) if pushed.errors.is_empty() => {
                        window.close_dialog(cx);
                        window.push_notice(text::board::sent(games(pushed.games)), cx);
                    }
                    Ok(Reply::Done(pushed)) => {
                        this.sending
                            .show_error(text::board::said::sent_lichess_refused(
                                games(pushed.games),
                                pushed.errors.join("; "),
                            ))
                    }
                    _ => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for PushDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let empty = self.pgn.read(cx).value().trim().is_empty();
        let target = self.target(cx);
        let no_rounds = self.round.is_none() && self.none_open;
        v_flex()
            .gap(space::M)
            .when(self.round.is_none(), |dialog| {
                dialog.child(match &self.rounds {
                    _ if no_rounds => {
                        widgets::hint(text::board::YOU_RUN_NO_BROADCAST_ROUND, &palette)
                            .into_any_element()
                    }
                    Some(rounds) => widgets::field(
                        text::board::ROUND.as_str(),
                        Select::new(rounds).accessibility_label(text::board::ROUND),
                        None,
                        &palette,
                    )
                    .into_any_element(),
                    None if self.reading.busy() => {
                        widgets::loading(text::board::READING_YOUR_ROUNDS, &palette)
                            .into_any_element()
                    }
                    None => div().into_any_element(),
                })
            })
            .child(Textarea::new(&self.pgn).aria_label("PGN"))
            .when(
                self.reading.needs_reconnect() || self.sending.needs_reconnect(),
                |dialog| {
                    dialog.child(widgets::reconnect_banner(
                        "broadcast-push-reconnect",
                        text::board::connect_again_to_allow_running_broadcasts(&self.account),
                        true,
                    ))
                },
            )
            .child(widgets::dialog_footer(
                self.sending
                    .error()
                    .or(self.reading.error())
                    .map(|error| ("broadcast-push-error", error)),
                None,
                [
                    Button::new("broadcast-push-cancel")
                        .ghost()
                        .label(text::CANCEL)
                        .on_click(|_, window, cx| window.close_dialog(cx))
                        .into_any_element(),
                    Button::new("broadcast-push-send")
                        .primary()
                        .icon(icon("send"))
                        .label(text::board::SEND)
                        .loading(self.sending.busy())
                        .disabled(empty || target.is_none())
                        .on_click(cx.listener(|this, _, window, cx| this.send(window, cx)))
                        .into_any_element(),
                ],
                &palette,
            ))
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::WindowExt as _;
    use kchess_contracts::calls;
    use kchess_contracts::types::{BroadcastPushed, MyBroadcastRound, Reply};

    use gpui_kit::{App, Context, FocusHandle, Focusable, IntoElement, Render, Window, div};
    use kchess_ui_nav::page::{Page, PageView as _};

    use crate::testing::{PageWindow, Started};

    struct Blank(FocusHandle);

    impl Render for Blank {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    impl Focusable for Blank {
        fn focus_handle(&self, _: &App) -> FocusHandle {
            self.0.clone()
        }
    }

    impl kchess_ui_nav::page::PageView for Blank {
        const PAGE: Page = Page::Watch;

        type Action = std::convert::Infallible;

        fn create(_: &mut Window, cx: &mut Context<Self>) -> Blank {
            Blank(cx.focus_handle())
        }
    }

    fn round(id: &str, name: &str, finished: bool) -> MyBroadcastRound {
        MyBroadcastRound {
            tour_id: "tour0001".into(),
            tour_name: "Club Open".into(),
            round_id: id.into(),
            round_name: name.into(),
            writeable: true,
            ongoing: !finished,
            finished,
            starts_at: None,
        }
    }

    #[test]
    fn only_rounds_that_still_take_games_are_offered() {
        let mut read_only = round("round003", "Round 3", false);
        read_only.writeable = false;
        let offered = super::open_rounds(&[
            round("round001", "Round 1", true),
            round("round002", "Round 2", false),
            read_only,
        ]);
        let offered: Vec<_> = offered
            .iter()
            .map(|round| round.value.to_string())
            .collect();
        assert_eq!(offered, ["round002"]);
    }

    #[gpui_kit::test]
    fn a_game_is_sent_to_the_open_round(cx: &mut gpui_kit::TestAppContext) {
        let (app, script) = Started::scripted(cx);
        script
            .answer::<calls::MyBroadcastRounds>(Reply::Done(vec![
                round("round001", "Round 1", true),
                round("round002", "Round 2", false),
            ]))
            .answer::<calls::PushBroadcastRound>(Reply::Done(BroadcastPushed {
                games: 1,
                errors: vec!["Illegal move".into()],
            }));
        let size = gpui_kit::size(gpui_kit::px(900.), gpui_kit::px(900.));
        let mut page = PageWindow::open(app, script.clone(), size, Blank::create);
        page.show();
        page.in_window(|window, cx| {
            super::open("alice".into(), None, Some("1. e4 *".into()), window, cx)
        });
        page.settle();
        page.click("broadcast-push-send");
        let sent = script.calls::<calls::PushBroadcastRound>();
        assert_eq!(sent[0][0], serde_json::json!("alice"));
        assert_eq!(sent[0][1], serde_json::json!("round002"));
        assert!(
            page.in_window(|window, cx| window.has_active_dialog(cx)),
            "Lichess refused a game, so the dialog stays"
        );
        script.answer::<calls::PushBroadcastRound>(Reply::Done(BroadcastPushed {
            games: 1,
            errors: Vec::new(),
        }));
        page.click("broadcast-push-send");
        assert!(!page.in_window(|window, cx| window.has_active_dialog(cx)));
    }
}
