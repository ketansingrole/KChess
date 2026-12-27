use super::*;
use kchess_contracts::check::NoteText;
use kchess_contracts::types::PlayerNote;
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::relabel::Placeholder as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

impl PlayersPage {
    pub(super) fn load_notes(&mut self, account: String, username: &str, cx: &mut Context<Self>) {
        self.notes = None;
        let notes = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::PlayerNotes {
                account: Username::new(account)?,
                username: Username::new(username.to_string())?,
            })
        }));
        self.notes_loading.load_reply(
            cx,
            "players",
            |this: &mut Self| &mut this.notes_loading,
            notes,
            |this, answer, _| {
                if let Ok(Reply::Done(notes)) = answer {
                    this.notes = Some(notes);
                }
            },
        );
    }

    pub(super) fn signed_in(&mut self, cx: &mut Context<Self>) {
        if self.notes_loading.needs_reconnect()
            && let (Some(account), Some(username)) = (self.extras_account.clone(), self.username())
        {
            self.load_notes(account, &username, cx);
        }
    }

    fn open_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(account), Some(username)) = (self.extras_account.clone(), self.username()) else {
            return;
        };
        let page = cx.entity().downgrade();
        let dialog = cx.new(|cx| NoteDialog::new(page, account, username, window, cx));
        let field = dialog.read(cx).text.clone();
        widgets::open_dialog(window, cx, move |modal, _, _| {
            modal
                .title(text::players::ADD_NOTE)
                .w(DialogSize::Small)
                .child(dialog.clone())
        });
        window.defer(cx, move |window, cx| {
            field.update(cx, |field, cx| field.focus(window, cx));
        });
    }

    pub(super) fn notes_card(&self, palette: &Palette, cx: &mut Context<Self>) -> Option<Div> {
        let account = self.extras_account.clone()?;
        let username = self.username()?;
        if account.eq_ignore_ascii_case(&username)
            || kchess_ui_app::accounts::handle(cx).read(cx).kid_mode(cx)
        {
            return None;
        }
        let card = widgets::card(palette).gap(space::S).child(
            h_flex()
                .justify_between()
                .items_center()
                .child(widgets::heading(text::players::NOTES, palette))
                .child(
                    Button::new("players-note-add")
                        .small()
                        .ghost()
                        .icon(icon("plus"))
                        .label(text::players::ADD_NOTE)
                        .disabled(self.notes.is_none())
                        .on_click(cx.listener(|this, _, window, cx| this.open_note(window, cx))),
                ),
        );
        if self.notes_loading.needs_reconnect() {
            return Some(card.child(widgets::reconnect_banner(
                "players-notes-reconnect",
                text::players::connect_again_to_allow_notes(&account),
                false,
            )));
        }
        if let Some(error) = self.notes_loading.error() {
            return Some(card.child(widgets::retry_line(
                "players-notes-retry",
                error.clone(),
                palette.error,
                cx.listener(move |this, _, _, cx| this.load_notes(account.clone(), &username, cx)),
            )));
        }
        let Some(notes) = &self.notes else {
            return Some(card.child(widgets::loading_rows(
                "players-notes-loading",
                text::players::LOADING,
                2,
                palette,
            )));
        };
        if notes.is_empty() {
            return Some(card.child(widgets::hint(text::players::ONLY_YOU_SEE_NOTES, palette)));
        }
        let now = kchess_games::now_ms() as f64;
        Some(card.children(notes.iter().enumerate().map(|(index, note)| {
            v_flex()
                .id(("players-note", index))
                .test_support()
                .aria_label(SharedString::from(note.text.clone()))
                .gap(space::XXS)
                .py(space::XS)
                .border_t_1()
                .border_color(palette.border)
                .child(div().text_size(font::BODY).child(note.text.clone()))
                .child(widgets::caption(
                    widgets::time_ago(note.date as f64, now),
                    palette,
                ))
        })))
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn notes_read(&self) -> bool {
        self.notes.is_some()
    }

    fn note_added(&mut self, text: String) {
        if let Some(notes) = &mut self.notes {
            notes.insert(
                0,
                PlayerNote {
                    text,
                    date: kchess_games::now_ms(),
                },
            );
        }
    }
}

pub(crate) struct NoteDialog {
    page: WeakEntity<PlayersPage>,
    account: String,
    username: String,
    pub(super) text: Entity<TextareaState>,
    saving: Loading,
    _subscriptions: Vec<Subscription>,
}

impl NoteDialog {
    fn new(
        page: WeakEntity<PlayersPage>,
        account: String,
        username: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> NoteDialog {
        let about = username.clone();
        let text = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(4)
                .placeholder_in_language(move || text::players::a_note_about(&about), window, cx)
        });
        let subscriptions = vec![cx.observe(&text, |_, _, cx| cx.notify())];
        NoteDialog {
            page,
            account,
            username,
            text,
            saving: Loading::default(),
            _subscriptions: subscriptions,
        }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text.read(cx).value().trim().to_string();
        if text.is_empty() || self.saving.busy() {
            return;
        }
        let turn = self.saving.start();
        cx.notify();
        let save = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::AddPlayerNote {
                account: Username::new(self.account.clone())?,
                username: Username::new(self.username.clone())?,
                text: NoteText::new(text.clone())?,
            })
        }));
        cx.spawn_in(window, async move |this, cx| {
            let answer = save.await;
            this.update_in(cx, |this, window, cx| {
                if !this.saving.settle_reply(turn, "players", &answer) {
                    return;
                }
                if let Ok(Reply::Done(_)) = answer {
                    this.page
                        .update(cx, |page, cx| {
                            page.note_added(text);
                            cx.notify();
                        })
                        .ok();
                    window.close_dialog(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for NoteDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let empty = self.text.read(cx).value().trim().is_empty();
        v_flex()
            .gap(space::M)
            .when(self.saving.needs_reconnect(), |dialog| {
                dialog.child(widgets::reconnect_banner(
                    "players-note-reconnect",
                    text::players::connect_again_to_allow_notes(&self.account),
                    true,
                ))
            })
            .child(Textarea::new(&self.text).aria_label(text::players::NOTE))
            .child(widgets::dialog_footer(
                self.saving
                    .error()
                    .map(|error| ("players-note-error", error)),
                None,
                [
                    Button::new("players-note-cancel")
                        .ghost()
                        .label(text::CANCEL)
                        .on_click(|_, window, cx| window.close_dialog(cx))
                        .into_any_element(),
                    Button::new("players-note-save")
                        .primary()
                        .icon(icon("check"))
                        .label(text::players::SAVE)
                        .loading(self.saving.busy())
                        .disabled(empty)
                        .on_click(cx.listener(|this, _, window, cx| this.save(window, cx)))
                        .into_any_element(),
                ],
                &palette,
            ))
    }
}
