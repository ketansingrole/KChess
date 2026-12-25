use super::*;

const ON: &str = "on";
const OFF: &str = "off";

fn chosen_on(select: &Entity<SelectState<Vec<Choice>>>, cx: &App) -> Option<bool> {
    let chosen = select.read(cx).selected_value()?;
    Some(chosen.as_ref() == ON)
}

pub(in crate::broadcasts) struct EventDialog {
    pub(super) page: WeakEntity<WatchPage>,
    pub(super) account: String,
    pub(super) editing: Option<BroadcastTourDetail>,
    pub(super) name: Entity<InputState>,
    pub(super) format: Entity<InputState>,
    pub(super) location: Entity<InputState>,
    pub(super) time_control: Entity<InputState>,
    pub(super) website: Entity<InputState>,
    pub(super) description: Entity<TextareaState>,
    pub(super) visibility: Entity<SelectState<Vec<Choice>>>,
    pub(super) show_scores: Entity<SelectState<Vec<Choice>>>,
    pub(super) show_rating_diffs: Entity<SelectState<Vec<Choice>>>,
    pub(super) team_table: bool,
    pub(super) saving: Loading,
    pub(super) _subscriptions: Vec<Subscription>,
}

impl EventDialog {
    pub(super) fn new(
        page: WeakEntity<WatchPage>,
        account: String,
        editing: Option<BroadcastTourDetail>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let info = editing
            .as_ref()
            .map(|tour| tour.info.clone())
            .unwrap_or_default();
        let name = line(
            window,
            cx,
            editing.as_ref().map(|t| t.name.clone()),
            text::NAME,
        );
        let format = line(window, cx, info.format.clone(), text::watch::FORMAT);
        let location = line(window, cx, info.location.clone(), text::watch::LOCATION);
        let time_control = line(
            window,
            cx,
            info.time_control.clone(),
            text::watch::TIME_CONTROL,
        );
        let website = line(window, cx, info.website.clone(), text::watch::WEBSITE);
        let description = cx.new(|cx| {
            let state = TextareaState::new(window, cx)
                .rows(3)
                .placeholder_in_language(text::watch::DESCRIPTION, window, cx);
            match editing.as_ref().and_then(|t| t.description.clone()) {
                Some(text) => state.default_value(text),
                None => state,
            }
        });
        let visibility = choices(
            vec![
                Choice::new(BroadcastVisibility::Public.as_str(), text::watch::EVERYONE),
                Choice::new(
                    BroadcastVisibility::Unlisted.as_str(),
                    text::watch::ANYONE_WITH_THE_LINK,
                ),
                Choice::new(BroadcastVisibility::Private.as_str(), text::watch::ONLY_YOU),
            ],
            editing
                .is_none()
                .then_some(BroadcastVisibility::Public.as_str()),
            window,
            cx,
        );
        let mut on_or_off = || {
            choices(
                vec![
                    Choice::new(ON, text::settings::ON),
                    Choice::new(OFF, text::settings::OFF),
                ],
                editing.is_none().then_some(ON),
                window,
                cx,
            )
        };
        let (show_scores, show_rating_diffs) = (on_or_off(), on_or_off());
        let subscriptions = vec![
            cx.observe(&name, |_, _, cx| cx.notify()),
            cx.observe(&visibility, |_, _, cx| cx.notify()),
            cx.observe(&show_scores, |_, _, cx| cx.notify()),
            cx.observe(&show_rating_diffs, |_, _, cx| cx.notify()),
        ];
        EventDialog {
            page,
            account,
            team_table: editing.as_ref().is_some_and(|tour| tour.team_table),
            editing,
            name,
            format,
            location,
            time_control,
            website,
            description,
            visibility,
            show_scores,
            show_rating_diffs,
            saving: Loading::default(),
            _subscriptions: subscriptions,
        }
    }

    pub(super) fn visibility(&self, cx: &App) -> Option<BroadcastVisibility> {
        let chosen = self.visibility.read(cx).selected_value()?;
        BroadcastVisibility::ALL
            .iter()
            .copied()
            .find(|visibility| visibility.as_str() == chosen.as_ref())
    }

    pub(super) fn form(&self, cx: &App) -> Option<BroadcastFormFields> {
        let kept = self
            .editing
            .as_ref()
            .map(|tour| tour.info.clone())
            .unwrap_or_default();
        let description = self.description.read(cx).value().trim().to_string();
        Some(BroadcastFormFields {
            name: text(&self.name, cx)?,
            info: BroadcastInfo {
                format: text(&self.format, cx),
                location: text(&self.location, cx),
                time_control: text(&self.time_control, cx),
                website: text(&self.website, cx),
                ..kept
            },
            description: (!description.is_empty()).then_some(description),
            show_scores: chosen_on(&self.show_scores, cx)?,
            show_rating_diffs: chosen_on(&self.show_rating_diffs, cx)?,
            team_table: self.team_table,
            visibility: self.visibility(cx)?,
        })
    }

    pub(super) fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.form(cx) else {
            return;
        };
        if self.saving.busy() {
            return;
        }
        let turn = self.saving.start();
        cx.notify();
        let core = cx.global::<AppCore>().clone();
        let account = Username::new(self.account.clone());
        let editing = self.editing.as_ref().map(|tour| tour.id.clone());
        let save = async move {
            match editing {
                Some(id) => core
                    .request(calls::build(|| {
                        Ok(calls::UpdateBroadcast {
                            account: account?,
                            tour_id: LichessId::new(id.clone())?,
                            form: BroadcastForm::new(form)?,
                        })
                    }))
                    .await
                    .map(|reply| reply.map(|_| id)),
                None => core
                    .request(calls::build(|| {
                        Ok(calls::CreateBroadcast {
                            account: account?,
                            form: BroadcastForm::new(form)?,
                        })
                    }))
                    .await
                    .map(|reply| reply.map(|tour| tour.id)),
            }
        };
        cx.spawn_in(window, async move |this, cx| {
            let answer = save.await;
            this.update_in(cx, |this, window, cx| {
                if !this.saving.settle_reply(turn, "watch", &answer) {
                    return;
                }
                if let Ok(Reply::Done(tour)) = answer {
                    window.close_dialog(cx);
                    this.page
                        .update(cx, |page, cx| page.adopt_tour(tour, None, window, cx))
                        .ok();
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for EventDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let ready = self.form(cx).is_some();
        let field = |label: &'static str, state: &Entity<InputState>| {
            widgets::field(label, Input::new(state).aria_label(label), None, &palette)
        };
        let on_or_off = |label: &'static str, state: &Entity<SelectState<Vec<Choice>>>| {
            let select = Select::new(state)
                .accessibility_label(label)
                .placeholder(text::settings::CHOOSE);
            widgets::field(label, select, None, &palette)
        };
        let pair = |a: Div, b: Div| h_flex().gap(space::L).child(a.flex_1()).child(b.flex_1());
        let editing = self.editing.is_some();
        v_flex()
            .gap(space::M)
            .child(field(text::NAME.as_str(), &self.name))
            .child(pair(
                field(text::watch::FORMAT.as_str(), &self.format),
                field(text::watch::LOCATION.as_str(), &self.location),
            ))
            .child(pair(
                field(text::watch::TIME_CONTROL.as_str(), &self.time_control),
                field(text::watch::WEBSITE.as_str(), &self.website),
            ))
            .child(widgets::field(
                text::watch::DESCRIPTION.as_str(),
                Textarea::new(&self.description).aria_label(text::watch::DESCRIPTION),
                None,
                &palette,
            ))
            .child(widgets::field(
                text::watch::WHO_CAN_SEE_IT.as_str(),
                Select::new(&self.visibility)
                    .accessibility_label(text::watch::WHO_CAN_SEE_IT)
                    .placeholder(text::watch::CHOOSE_WHO_CAN_SEE_IT),
                None,
                &palette,
            ))
            .child(pair(
                on_or_off(text::watch::SHOW_SCORES.as_str(), &self.show_scores),
                on_or_off(
                    text::watch::SHOW_RATING_CHANGES.as_str(),
                    &self.show_rating_diffs,
                ),
            ))
            .child(event_switch(
                ("broadcast-team-table", text::watch::TEAM_STANDINGS.as_str()),
                self.team_table,
                |this, on| this.team_table = on,
                cx,
            ))
            .when(self.saving.needs_reconnect(), |form| {
                form.child(widgets::reconnect_banner(
                    "broadcast-event-reconnect",
                    text::watch::connect_again_to_allow_running_broadcasts(&self.account),
                    true,
                ))
            })
            .child(widgets::dialog_footer(
                self.saving
                    .error()
                    .map(|error| ("broadcast-event-error", error)),
                None,
                [
                    Button::new("broadcast-event-cancel")
                        .ghost()
                        .label(text::CANCEL)
                        .on_click(|_, window, cx| window.close_dialog(cx))
                        .into_any_element(),
                    Button::new("broadcast-event-save")
                        .primary()
                        .icon(icon(if editing { "check" } else { "plus" }))
                        .label(if editing {
                            text::watch::SAVE
                        } else {
                            text::watch::CREATE_BROADCAST
                        })
                        .loading(self.saving.busy())
                        .disabled(!ready || self.saving.busy())
                        .on_click(cx.listener(|this, _, window, cx| this.save(window, cx)))
                        .into_any_element(),
                ],
                &palette,
            ))
    }
}

pub(in crate::broadcasts) struct RoundDialog {
    pub(super) page: WeakEntity<WatchPage>,
    pub(super) account: String,
    pub(super) tour: String,
    pub(super) editing: Option<BroadcastRoundRef>,
    pub(super) name: Entity<InputState>,
    pub(super) source: Entity<SelectState<Vec<Choice>>>,
    pub(super) value: Entity<TextareaState>,
    pub(super) starts: Entity<InputState>,
    pub(super) delay: Entity<InputState>,
    pub(super) saving: Loading,
    pub(super) _subscriptions: Vec<Subscription>,
}

impl RoundDialog {
    pub(super) fn new(
        page: WeakEntity<WatchPage>,
        account: String,
        tour: String,
        editing: Option<BroadcastRoundRef>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = line(
            window,
            cx,
            editing.as_ref().map(|r| r.name.clone()),
            text::watch::ROUND_1,
        );
        let mut sources = Vec::new();
        if editing.is_some() {
            sources.push(Choice::new(KEEP_SOURCE, text::watch::AS_IT_IS));
        }
        sources.extend([
            Choice::new(
                BroadcastSourceKind::Push.as_str(),
                text::watch::SENT_FROM_KCHESS,
            ),
            Choice::new(
                BroadcastSourceKind::Url.as_str(),
                text::watch::A_PGN_ADDRESS,
            ),
            Choice::new(
                BroadcastSourceKind::Urls.as_str(),
                text::watch::SEVERAL_PGN_ADDRESSES,
            ),
            Choice::new(
                BroadcastSourceKind::Ids.as_str(),
                text::watch::LICHESS_GAMES,
            ),
            Choice::new(
                BroadcastSourceKind::Users.as_str(),
                text::watch::LICHESS_PLAYERS_GAMES,
            ),
        ]);
        let first = if editing.is_some() {
            KEEP_SOURCE
        } else {
            BroadcastSourceKind::Push.as_str()
        };
        let source = choices(sources, Some(first), window, cx);
        let value = cx.new(|cx| TextareaState::new(window, cx).rows(3));
        let starts = line(
            window,
            cx,
            editing
                .as_ref()
                .and_then(|r| r.starts_at)
                .map(|at| crate::dates::start_field(at as f64)),
            text::watch::YYYY_MM_DD_HH_MM,
        );
        let delay = line(window, cx, None, text::watch::SECONDS);
        let subscriptions = vec![
            cx.observe(&name, |_, _, cx| cx.notify()),
            cx.observe(&source, |_, _, cx| cx.notify()),
            cx.observe(&starts, |_, _, cx| cx.notify()),
            cx.observe(&delay, |_, _, cx| cx.notify()),
        ];
        RoundDialog {
            page,
            account,
            tour,
            editing,
            name,
            source,
            value,
            starts,
            delay,
            saving: Loading::default(),
            _subscriptions: subscriptions,
        }
    }

    pub(super) fn source_kind(&self, cx: &App) -> Option<BroadcastSourceKind> {
        let chosen = self.source.read(cx).selected_value()?;
        BroadcastSourceKind::ALL
            .iter()
            .copied()
            .find(|kind| kind.as_str() == chosen.as_ref())
    }

    pub(super) fn start_problem(&self, cx: &App) -> Option<&'static str> {
        let typed = text(&self.starts, cx)?;
        crate::dates::parse_start(&typed)
            .is_none()
            .then_some(text::watch::WRITE_THE_START_AS_2026_10.as_str())
    }

    pub(super) fn delay_problem(&self, cx: &App) -> Option<&'static str> {
        let typed = text(&self.delay, cx)?;
        typed
            .parse::<u32>()
            .ok()
            .filter(|delay| *delay <= 3600)
            .is_none()
            .then_some(text::watch::UP_TO_3600_SECONDS.as_str())
    }

    pub(super) fn form(&self, cx: &App) -> Option<BroadcastRoundFormFields> {
        if self.start_problem(cx).is_some() || self.delay_problem(cx).is_some() {
            return None;
        }
        let source = self.source_kind(cx).map(|kind| BroadcastSource {
            kind,
            value: self.value.read(cx).value().trim().to_string(),
        });
        Some(BroadcastRoundFormFields {
            name: text(&self.name, cx)?,
            source,
            starts_at: text(&self.starts, cx)
                .and_then(|typed| crate::dates::parse_start(&typed))
                .map(|at| at as i64),
            delay: text(&self.delay, cx).and_then(|typed| typed.parse().ok()),
        })
    }

    pub(super) fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(round) = self.form(cx) else {
            return;
        };
        if self.saving.busy() {
            return;
        }
        let turn = self.saving.start();
        cx.notify();
        let core = cx.global::<AppCore>().clone();
        let account = Username::new(self.account.clone());
        let save = match &self.editing {
            Some(editing) => core
                .request(calls::build(|| {
                    Ok(calls::UpdateBroadcastRound {
                        account: account?,
                        round_id: LichessId::new(editing.id.clone())?,
                        round: BroadcastRoundForm::new(round)?,
                    })
                }))
                .boxed_local(),
            None => core
                .request(calls::build(|| {
                    Ok(calls::CreateBroadcastRound {
                        account: account?,
                        tour_id: LichessId::new(self.tour.clone())?,
                        round: BroadcastRoundForm::new(round)?,
                    })
                }))
                .boxed_local(),
        };
        let tour = self.tour.clone();
        cx.spawn_in(window, async move |this, cx| {
            let answer = save.await;
            this.update_in(cx, |this, window, cx| {
                if !this.saving.settle_reply(turn, "watch", &answer) {
                    return;
                }
                if let Ok(Reply::Done(round)) = answer {
                    window.close_dialog(cx);
                    this.page
                        .update(cx, |page, cx| {
                            page.adopt_tour(tour.clone(), Some(round.id), window, cx)
                        })
                        .ok();
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for RoundDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let ready = self.form(cx).is_some();
        let kind = self.source_kind(cx);
        let placeholder = match kind {
            Some(BroadcastSourceKind::Url) => Some("https://example.com/games.pgn"),
            Some(BroadcastSourceKind::Urls) => Some(text::watch::ONE_ADDRESS_A_LINE.as_str()),
            Some(BroadcastSourceKind::Ids) => Some(text::watch::UP_TO_100_GAME_IDS.as_str()),
            Some(BroadcastSourceKind::Users) => Some(text::watch::UP_TO_100_USERNAMES.as_str()),
            _ => None,
        };
        let editing = self.editing.is_some();
        let pair = |a: Div, b: Div| h_flex().gap(space::L).child(a.flex_1()).child(b.flex_1());
        v_flex()
            .gap(space::M)
            .child(widgets::field(
                text::NAME.as_str(),
                Input::new(&self.name).aria_label(text::NAME),
                None,
                &palette,
            ))
            .child(widgets::field(
                text::watch::GAMES_FROM.as_str(),
                Select::new(&self.source).accessibility_label(text::watch::GAMES_FROM),
                None,
                &palette,
            ))
            .children(placeholder.map(|placeholder| {
                widgets::field(
                    text::watch::SOURCE.as_str(),
                    Textarea::new(&self.value).aria_label(placeholder),
                    None,
                    &palette,
                )
            }))
            .child(pair(
                widgets::field(
                    text::watch::STARTS.as_str(),
                    Input::new(&self.starts).aria_label(text::watch::STARTS),
                    self.start_problem(cx).map(SharedString::new_static),
                    &palette,
                ),
                widgets::field(
                    text::watch::DELAY.as_str(),
                    Input::new(&self.delay).aria_label(text::watch::DELAY),
                    self.delay_problem(cx).map(SharedString::new_static),
                    &palette,
                ),
            ))
            .when(self.saving.needs_reconnect(), |form| {
                form.child(widgets::reconnect_banner(
                    "broadcast-round-reconnect",
                    text::watch::connect_again_to_allow_running_broadcasts(&self.account),
                    true,
                ))
            })
            .child(widgets::dialog_footer(
                self.saving
                    .error()
                    .map(|error| ("broadcast-round-error", error)),
                None,
                [
                    Button::new("broadcast-round-cancel")
                        .ghost()
                        .label(text::CANCEL)
                        .on_click(|_, window, cx| window.close_dialog(cx))
                        .into_any_element(),
                    Button::new("broadcast-round-save")
                        .primary()
                        .icon(icon(if editing { "check" } else { "plus" }))
                        .label(if editing {
                            text::watch::SAVE
                        } else {
                            text::watch::ADD_ROUND
                        })
                        .loading(self.saving.busy())
                        .disabled(!ready || self.saving.busy())
                        .on_click(cx.listener(|this, _, window, cx| this.save(window, cx)))
                        .into_any_element(),
                ],
                &palette,
            ))
    }
}

pub(super) fn line(
    window: &mut Window,
    cx: &mut App,
    value: Option<String>,
    placeholder: text::Message,
) -> Entity<InputState> {
    cx.new(|cx| {
        let state = InputState::new(window, cx).placeholder_in_language(placeholder, window, cx);
        match value {
            Some(value) => state.default_value(value),
            None => state,
        }
    })
}

pub(super) fn event_switch(
    (id, label): (&'static str, &'static str),
    on: bool,
    set: fn(&mut EventDialog, bool),
    cx: &Context<EventDialog>,
) -> Div {
    widgets::switch_row(
        id,
        label,
        on,
        false,
        cx.listener(move |this, on: &bool, _, cx| {
            set(this, *on);
            cx.notify();
        }),
    )
    .text_size(font::LARGE)
}

pub(super) fn choices(
    items: Vec<Choice>,
    chosen: Option<&str>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<SelectState<Vec<Choice>>> {
    let state = cx.new(|cx| SelectState::new(items, None, window, cx));
    if let Some(chosen) = chosen {
        let chosen = SharedString::from(chosen.to_string());
        state.update(cx, |state, cx| {
            state.set_selected_value(&chosen, window, cx)
        });
    }
    state
}

pub(super) fn text(state: &Entity<InputState>, cx: &App) -> Option<String> {
    Some(state.read(cx).value().trim().to_string()).filter(|text| !text.is_empty())
}
