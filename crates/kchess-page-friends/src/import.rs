use super::*;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;

pub(crate) struct ImportDialog {
    list_scroll: widgets::NestedScroll,
    report: Option<FollowingReport>,
    loading: Loading,
    selected: HashSet<String>,
    show_removed: bool,
    filter: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

impl ImportDialog {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Self>) -> ImportDialog {
        let filter = cx.new(|cx| {
            InputState::new(window, cx).placeholder_in_language(
                text::friends::FILTER_BY_NAME,
                window,
                cx,
            )
        });
        let subscriptions = vec![cx.subscribe(&filter, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })];
        let mut dialog = ImportDialog {
            list_scroll: widgets::NestedScroll::new(),
            report: None,
            loading: Loading::default(),
            selected: HashSet::new(),
            show_removed: false,
            filter,
            _subscriptions: subscriptions,
        };
        dialog.load(cx);
        dialog
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let following = cx.global::<AppCore>().lookup(calls::Following {});
        self.loading.load(
            cx,
            "friends",
            |this: &mut Self| &mut this.loading,
            following,
            |this, answer, _| {
                if let Ok(report) = answer {
                    this.report = Some(report);
                }
            },
        );
        cx.notify();
    }

    fn candidates(&self, cx: &App) -> Vec<FollowedUser> {
        let needle = self.filter.read(cx).value().trim().to_lowercase();
        self.report
            .iter()
            .flat_map(|report| &report.users)
            .filter(|user| !user.already_added)
            .filter(|user| self.show_removed || !user.dismissed)
            .filter(|user| needle.is_empty() || user.username.to_lowercase().contains(&needle))
            .cloned()
            .collect()
    }
}

impl ImportDialog {
    fn render_report(
        &self,
        users: &[FollowedUser],
        candidates: &[FollowedUser],
        palette: &Palette,
        cx: &Context<Self>,
    ) -> AnyElement {
        let already = users.iter().filter(|user| user.already_added).count();
        let removed = users
            .iter()
            .filter(|user| user.dismissed && !user.already_added)
            .count();
        let all_selected = !candidates.is_empty()
            && candidates
                .iter()
                .all(|user| self.selected.contains(&user.username));
        let several = accounts::handle(cx).read(cx).connected().len() > 1;
        v_flex()
            .gap(space::S)
            .child(
                h_flex()
                    .gap(space::S)
                    .child(div().flex_1().child(
                        Input::new(&self.filter).aria_label(text::friends::FILTER_FOLLOWED_PLAYERS),
                    ))
                    .child(
                        Button::new("import-all")
                            .outline()
                            .label(if all_selected {
                                text::friends::CLEAR
                            } else {
                                text::friends::SELECT_ALL
                            })
                            .disabled(candidates.is_empty())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let names: Vec<String> = this
                                    .candidates(cx)
                                    .into_iter()
                                    .map(|user| user.username)
                                    .collect();
                                if all_selected {
                                    this.selected.clear();
                                } else {
                                    this.selected.extend(names);
                                }
                                cx.notify();
                            })),
                    ),
            )
            .child(if candidates.is_empty() {
                widgets::empty_state(
                    icon("users"),
                    if users.is_empty() {
                        text::friends::NO_FOLLOWED_PLAYERS_FOUND
                    } else {
                        text::friends::NOBODY_NEW_TO_ADD
                    },
                    if users.is_empty() {
                        text::friends::FOLLOW_PLAYERS_ON_LICHESS_ORG_AND
                    } else {
                        text::friends::EVERYONE_THEY_FOLLOW_IS_ALREADY_IN
                    },
                    palette,
                )
                .into_any_element()
            } else {
                widgets::nested_scroll(
                    v_flex().id("import-list").max_h(px(320.)),
                    &self.list_scroll,
                )
                .children(
                    candidates.iter().enumerate().map(|(index, user)| {
                        self.render_candidate(index, user, several, palette, cx)
                    }),
                )
                .into_any_element()
            })
            .child(
                h_flex()
                    .gap(space::XS)
                    .text_size(font::SMALL)
                    .text_color(palette.text_muted)
                    .child(text::friends::already_added(already))
                    .when(removed > 0, |row| {
                        row.child(self.render_removed_toggle(removed, palette, cx))
                    }),
            )
            .into_any_element()
    }

    fn render_candidate(
        &self,
        index: usize,
        user: &FollowedUser,
        several: bool,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> Div {
        let name = user.username.clone();
        let checked = self.selected.contains(&name);
        let mut ratings = Vec::new();
        if let Some(blitz) = user.ratings.blitz {
            ratings.push(text::friends::blitz(blitz));
        }
        if let Some(rapid) = user.ratings.rapid {
            ratings.push(text::friends::rapid(rapid));
        }
        let via: Vec<String> = user
            .followed_by
            .iter()
            .map(|name| format!("@{name}"))
            .collect();
        let toggled = name.clone();
        h_flex()
            .gap(space::S)
            .py(space::S_NUDGE)
            .child(
                Checkbox::new(("import-user", index))
                    .checked(checked)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.selected.remove(&toggled) {
                            this.selected.insert(toggled.clone());
                        }
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(format!("@{name}")),
            )
            .children(
                user.title
                    .clone()
                    .map(|title| widgets::badge(title, Look::Primary, palette)),
            )
            .when(user.dismissed, |row| {
                row.child(widgets::badge(
                    text::friends::REMOVED_BEFORE,
                    Look::NeutralSoft,
                    palette,
                ))
            })
            .child(div().flex_1())
            .child(widgets::caption(ratings.join(" · "), palette))
            .when(several, |row| {
                row.child(widgets::caption(
                    text::friends::via(via.join(", ")),
                    palette,
                ))
            })
    }

    fn render_removed_toggle(
        &self,
        removed: usize,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        div()
            .id("import-removed")
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(if self.show_removed {
                text::friends::hide_removed(removed)
            } else {
                text::friends::show_removed(removed)
            })
            .underline()
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                this.show_removed = !this.show_removed;
                cx.notify();
            }))
            .child(if self.show_removed {
                text::friends::hide_removed(removed)
            } else {
                text::friends::show_removed(removed)
            })
            .test_support()
    }
}

impl Render for ImportDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let users: Vec<FollowedUser> = self
            .report
            .as_ref()
            .map(|report| report.users.clone())
            .unwrap_or_default();
        let candidates = self.candidates(cx);
        let problems: Vec<FollowingProblem> = self
            .report
            .as_ref()
            .map(|report| report.problems.clone())
            .unwrap_or_default();
        let count = self.selected.len();
        let body: AnyElement = if self.loading.busy() {
            h_flex()
                .gap(space::S)
                .text_color(palette.text_muted)
                .child(widgets::spinner(widgets::SpinnerSize::BesideText))
                .child(text::friends::ASKING_LICHESS)
                .into_any_element()
        } else if self.report.is_some() {
            self.render_report(&users, &candidates, &palette, cx)
        } else {
            div().into_any_element()
        };
        v_flex()
            .gap(space::M)
            .child(widgets::hint(
                text::friends::PLAYERS_YOUR_CONNECTED_ACCOUNTS_FOLLOW_ON,
                &palette,
            ))
            .children(problems.iter().map(|problem| {
                h_flex()
                    .gap(space::S)
                    .p(space::M)
                    .rounded(radii::BOX)
                    .bg(kchess_ui::theme::tint(
                        palette.warning,
                        kchess_ui::theme::Tint::Faint,
                    ))
                    .text_size(font::BODY)
                    .child(icon("triangle-alert").size(icon_size::SMALL))
                    .child(text::friends::could_not_read_who_it_follows(
                        &problem.account,
                        &problem.message,
                    ))
            }))
            .children(self.loading.error().map(|error| {
                div()
                    .text_size(font::BODY)
                    .text_color(palette.error)
                    .child(text::friends::could_not_reach_lichess(error))
            }))
            .child(body)
            .child(
                h_flex()
                    .justify_between()
                    .pt(space::S)
                    .child(widgets::caption(text::friends::selected(count), &palette))
                    .child(
                        Button::new("import-add")
                            .primary()
                            .icon(icon("user-plus"))
                            .label(kchess_ui::text::add_players(count))
                            .disabled(count == 0)
                            .on_click(cx.listener(|this, _, window, cx| {
                                let names: Vec<String> = this.selected.iter().cloned().collect();
                                accounts::handle(cx)
                                    .update(cx, |accounts, cx| accounts.import(names, window, cx));
                                window.close_dialog(cx);
                            })),
                    ),
            )
    }
}
