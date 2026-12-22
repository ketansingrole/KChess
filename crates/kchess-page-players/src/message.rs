use super::*;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::relabel::Placeholder as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

pub(crate) struct MessageDialog {
    account: String,
    username: String,
    pub(super) text: Entity<TextareaState>,
    sending: Loading,
    _subscriptions: Vec<Subscription>,
}

impl MessageDialog {
    pub(super) fn new(
        account: String,
        username: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> MessageDialog {
        let text = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(5)
                .placeholder_in_language(text::players::WRITE_A_MESSAGE, window, cx)
        });
        let subscriptions = vec![cx.observe(&text, |_, _, cx| cx.notify())];
        MessageDialog {
            account,
            username,
            text,
            sending: Loading::default(),
            _subscriptions: subscriptions,
        }
    }

    pub(super) fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text.read(cx).value().trim().to_string();
        if text.is_empty() || self.sending.busy() {
            return;
        }
        let turn = self.sending.start();
        cx.notify();
        let send = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::SendMessage {
                account: Username::new(self.account.clone())?,
                username: Username::new(self.username.clone())?,
                text: MessageText::new(text)?,
            })
        }));
        cx.spawn_in(window, async move |this, cx| {
            let answer = send.await;
            this.update_in(cx, |this, window, cx| {
                if !this.sending.settle_reply(turn, "players", &answer) {
                    return;
                }
                if let Ok(Reply::Done(_)) = answer {
                    window.close_dialog(cx);
                    window.push_notice(text::players::message_sent_to(&this.username), cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for MessageDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let empty = self.text.read(cx).value().trim().is_empty();
        v_flex()
            .gap(space::M)
            .child(widgets::hint(
                text::players::sent_from_as_a_lichess_private(&self.account),
                &palette,
            ))
            .when(self.sending.needs_reconnect(), |dialog| {
                dialog.child(widgets::reconnect_banner(
                    "message-reconnect",
                    text::players::connect_again_to_allow_sending_messages(&self.account),
                    true,
                ))
            })
            .child(Textarea::new(&self.text).aria_label(text::players::MESSAGE))
            .children(self.sending.error().map(|error| {
                div()
                    .text_size(font::BODY)
                    .text_color(palette.error)
                    .child(error)
            }))
            .child(
                h_flex()
                    .justify_row_end()
                    .gap(space::S)
                    .child(
                        Button::new("message-cancel")
                            .ghost()
                            .label(text::CANCEL)
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("message-send")
                            .primary()
                            .icon(icon("send"))
                            .label(text::players::SEND)
                            .loading(self.sending.busy())
                            .disabled(empty)
                            .on_click(cx.listener(|this, _, window, cx| this.send(window, cx))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {

    #[gpui_kit::test]
    fn sending_again_clears_the_reconnect_banner(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let (mut app, _script) = kchess_ui_board::testing::Started::scripted(cx);
        let reconnect = app.with_window(|window, cx| {
            let dialog =
                cx.new(|cx| super::MessageDialog::new("Alice".into(), "Bob".into(), window, cx));
            dialog.update(cx, |dialog, cx| {
                dialog.sending.show_reconnect();
                dialog
                    .text
                    .update(cx, |text, cx| text.set_value("Good game!", window, cx));
                dialog.send(window, cx);
                dialog.sending.needs_reconnect()
            })
        });
        assert!(!reconnect);
    }
}
