use super::*;

impl OnlinePage {
    pub(super) fn form(&self, online: &OnlineState, cx: &App, palette: &Palette) -> Div {
        let form = online.form.clone();
        let connected = crate::accounts::handle(cx).read(cx).connected();
        let active = crate::accounts::handle(cx)
            .read(cx)
            .active(cx)
            .unwrap_or_default();
        let targeted = !form.target.trim().is_empty() && !form.computer;
        let direct = targeted || form.computer;
        let allowed = form.correspondence || can_play_online(form.minutes, form.increment, direct);
        let mut card = widgets::card(palette)
            .gap(space::L)
            .flex_1()
            .min_w(px(340.))
            .child(opponent_head(form.computer, palette));
        if connected.len() > 1 {
            card = card.child(form_field(
                text::online::ACCOUNT.as_str(),
                None,
                Select::new(&self.account_select)
                    .accessibility_label(text::online::ACCOUNT)
                    .into_any_element(),
                palette,
            ));
        }
        card = self.with_clock_fields(card, &form, palette);
        card = self.with_side_fields(card, &form, palette);
        card = card.children(limit_banner(&form, direct));
        card.child(form_footer(
            online,
            (targeted, allowed),
            &active,
            palette,
            cx,
        ))
    }

    pub(super) fn with_clock_fields(
        &self,
        mut card: Div,
        form: &crate::state::Form,
        palette: &Palette,
    ) -> Div {
        card = card.child(form_field(
            text::online::KIND_OF_GAME.as_str(),
            None,
            form_pills(
                "online-mode",
                vec![
                    (Some(icon("timer")), text::online::REAL_TIME.into()),
                    (Some(icon("mail")), text::SPEED_CORRESPONDENCE.into()),
                ],
                usize::from(form.correspondence),
                |form, index| form.correspondence = index == 1,
                palette,
            ),
            palette,
        ));
        if form.computer {
            card = card.child(form_field(
                text::online::LEVEL.as_str(),
                None,
                form_pills(
                    "online-level",
                    (1..=8).map(|level| (None, level.to_string())).collect(),
                    usize::from(form.level.clamp(1, 8) - 1),
                    |form, index| form.level = index as u8 + 1,
                    palette,
                ),
                palette,
            ));
        }
        card = card.child(form_field(
            text::online::VARIANT.as_str(),
            Some(text::variant_hint(form.variant).as_str().to_string()),
            Select::new(&self.variant_select)
                .accessibility_label(text::online::VARIANT)
                .into_any_element(),
            palette,
        ));
        if form.correspondence {
            card = card.child(form_field(
                text::online::DAYS_PER_MOVE.as_str(),
                None,
                form_pills(
                    "online-days",
                    CORRESPONDENCE_DAYS
                        .iter()
                        .map(|days| {
                            (
                                None,
                                kchess_ui::text::days_count(days.max(0.).round() as u64),
                            )
                        })
                        .collect(),
                    CORRESPONDENCE_DAYS
                        .iter()
                        .position(|days| *days == form.days)
                        .unwrap_or(2),
                    |form, index| form.days = CORRESPONDENCE_DAYS[index],
                    palette,
                ),
                palette,
            ));
        } else {
            card = card
                .child(form_field(
                    text::online::TIME_CONTROL.as_str(),
                    None,
                    time_grid(form.minutes, palette).into_any_element(),
                    palette,
                ))
                .child(form_field(
                    text::online::INCREMENT_PER_MOVE.as_str(),
                    None,
                    form_pills(
                        "online-increment",
                        INCREMENTS.iter().map(|s| (None, format!("{s}s"))).collect(),
                        INCREMENTS
                            .iter()
                            .position(|s| *s == form.increment)
                            .unwrap_or(0),
                        |form, index| form.increment = INCREMENTS[index],
                        palette,
                    ),
                    palette,
                ));
        }
        card
    }

    pub(super) fn with_side_fields(
        &self,
        mut card: Div,
        form: &crate::state::Form,
        palette: &Palette,
    ) -> Div {
        card = card.child(form_field(
            text::online::PLAY_AS.as_str(),
            None,
            form_pills(
                "online-color",
                vec![
                    (Some(icon("shuffle")), text::online::RANDOM.into()),
                    (Some(icon("circle")), text::SIDE_WHITE.into()),
                    (Some(icon("circle-dot")), text::SIDE_BLACK.into()),
                ],
                ChallengeColor::ALL
                    .iter()
                    .position(|color| *color == form.color)
                    .unwrap_or_default(),
                |form, index| form.color = ChallengeColor::ALL[index],
                palette,
            ),
            palette,
        ));
        if !form.computer {
            card = card
                .child(form_field(
                    text::online::GAME_TYPE.as_str(),
                    None,
                    form_pills(
                        "online-rated",
                        vec![
                            (Some(icon("coffee")), text::online::CASUAL.into()),
                            (Some(icon("trophy")), text::online::RATED.into()),
                        ],
                        usize::from(form.rated),
                        |form, index| form.rated = index == 1,
                        palette,
                    ),
                    palette,
                ))
                .child(form_field(
                    text::online::CHALLENGE_A_SPECIFIC_PLAYER.as_str(),
                    Some(text::online::OPTIONAL_UNLOCKS_BLITZ.into()),
                    Input::new(&self.target)
                        .prefix(icon("user-search").size(icon_size::SMALL))
                        .into_any_element(),
                    palette,
                ));
        }
        card
    }
}

pub(super) fn form_pills(
    id: &'static str,
    labels: Vec<(Option<gpui_kit::component::Icon>, String)>,
    selected: usize,
    choose: fn(&mut crate::state::Form, usize),
    palette: &Palette,
) -> AnyElement {
    widgets::pills(
        id,
        labels
            .into_iter()
            .map(|(glyph, label)| Pill {
                icon: glyph,
                label: label.into(),
                badge: None,
                disabled: false,
            })
            .collect(),
        selected,
        move |index, _, cx| {
            crate::state::handle(cx).update(cx, |online, cx| {
                choose(&mut online.form, index);
                cx.notify();
            })
        },
        false,
        palette,
    )
    .into_any_element()
}

pub(super) fn form_field(
    label: &str,
    hint: Option<String>,
    control: AnyElement,
    palette: &Palette,
) -> Div {
    v_flex()
        .gap(space::S)
        .child(
            h_flex()
                .gap(space::XS)
                .text_label()
                .child(label.to_string())
                .children(hint.map(|hint| {
                    div()
                        .font_weight(FontWeight::NORMAL)
                        .text_color(palette.text_muted)
                        .child(format!("— {hint}"))
                })),
        )
        .child(control)
}

pub(super) fn time_grid(minutes_now: f64, palette: &Palette) -> Div {
    let columns = 3;
    let cells: Vec<AnyElement> = TIME_CONTROLS
        .iter()
        .enumerate()
        .map(|(index, (minutes, label))| {
            let chosen = minutes_now == *minutes;
            v_flex()
                .id(("time-control", index))
                .role(Role::Button)
                .keyboard_focus(palette.primary)
                .aria_label(label.to_string())
                .aria_selected(chosen)
                .flex_1()
                .min_w_0()
                .items_start()
                .gap(space::XXS)
                .px(space::M)
                .py(space::S)
                .rounded(radii::BOX)
                .border_1()
                .border_color(if chosen {
                    palette.primary
                } else {
                    palette.border
                })
                .bg(if chosen {
                    crate::theme::tint(palette.primary, kchess_ui::theme::Tint::Faint)
                } else {
                    palette.bg
                })
                .text_color(palette.text)
                .cursor_pointer()
                .when(!chosen, |cell| cell.pressable_tile(palette))
                .on_click(set_form(|form, value| form.minutes = value, *minutes))
                .child(div().text_label().child(text::online::min_2(minutes)))
                .child(
                    div()
                        .text_size(font::CAPTION)
                        .text_color(palette.text_muted)
                        .child(*label),
                )
                .into_any_element()
        })
        .collect();
    let mut rows = Vec::new();
    let mut cells = cells.into_iter().peekable();
    while cells.peek().is_some() {
        rows.push(
            h_flex()
                .gap(space::S)
                .children(cells.by_ref().take(columns)),
        );
    }
    v_flex().gap(space::S).children(rows)
}

pub(super) fn opponent_head(computer: bool, palette: &Palette) -> Div {
    h_flex()
        .justify_between()
        .gap(space::M)
        .child(widgets::heading(text::online::FIND_A_GAME, palette))
        .child(widgets::pills(
            "online-opponent",
            vec![
                Pill {
                    icon: Some(icon("users")),
                    label: text::online::A_PERSON.text(),
                    badge: None,
                    disabled: false,
                },
                Pill {
                    icon: Some(icon("cpu")),
                    label: text::online::LICHESS_AI.text(),
                    badge: None,
                    disabled: false,
                },
            ],
            usize::from(computer),
            |index, _, cx| {
                crate::state::handle(cx).update(cx, |online, cx| {
                    online.form.computer = index == 1;
                    cx.notify();
                })
            },
            true,
            palette,
        ))
}

pub(super) fn limit_banner(
    form: &crate::state::Form,
    direct: bool,
) -> Option<widgets::StatusBanner> {
    let allowed = form.correspondence || can_play_online(form.minutes, form.increment, direct);
    let blitz_needs_target = !direct
        && !can_play_online(form.minutes, form.increment, false)
        && can_direct_challenge(form.minutes, form.increment);
    let perf = perf_for(form.minutes, form.increment);
    if !allowed {
        Some(
            widgets::StatusBanner::new(
                widgets::Tone::Alert,
                icon("triangle-alert"),
                text::online::lichess_blocks_here(perf, &form.minutes, &form.increment).into(),
            )
            .detail(
                if blitz_needs_target {
                    text::online::ADD_A_USERNAME_ABOVE_TO_SEND
                } else {
                    text::online::PICK_BLITZ_OR_SLOWER_FOR_A
                }
                .into(),
            ),
        )
    } else if form.correspondence && !direct {
        Some(
            widgets::StatusBanner::new(
                widgets::Tone::Plain,
                icon("info"),
                text::online::A_PUBLIC_CORRESPONDENCE_SEEK_STAYS_OPEN.into(),
            )
            .detail(text::online::LICHESS_HAS_NO_WAY_FOR_APPS.into()),
        )
    } else {
        None
    }
}

pub(super) fn form_footer(
    online: &OnlineState,
    (targeted, allowed): (bool, bool),
    active: &str,
    palette: &Palette,
    cx: &App,
) -> Div {
    let form = &online.form;
    let estimated = total_seconds(form.minutes, form.increment) / 60.;
    let downloaded = crate::accounts::handle(cx).read(cx).downloaded(active);
    let summary_line = summary(form, Some(text::variant_named(form.variant).as_str()));
    h_flex()
        .justify_between()
        .gap(space::M)
        .pt(space::L)
        .border_t_1()
        .border_color(palette.border)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .text_size(font::BODY)
                .child(div().font_weight(FontWeight::MEDIUM).child(summary_line))
                .when(!form.correspondence, |column| {
                    column.child(widgets::caption(
                        text::online::min_estimated(kchess_ui::locale::decimal(estimated, 1)),
                        palette,
                    ))
                })
                .child(widgets::caption(
                    text::online::data_used_so_far_by(active, widgets::format_bytes(downloaded)),
                    palette,
                )),
        )
        .child(
            Button::new("online-start")
                .primary()
                .large()
                .flex_none()
                .icon(if form.computer {
                    icon("cpu")
                } else if targeted {
                    icon("send")
                } else {
                    icon("search")
                })
                .label(if form.computer {
                    text::online::PLAY_LICHESS_AI
                } else if targeted {
                    text::online::SEND_CHALLENGE
                } else if form.correspondence {
                    text::online::CREATE_SEEK
                } else {
                    text::online::FIND_OPPONENT
                })
                .loading(online.busy)
                .disabled(!allowed || online.busy)
                .on_click(|_, _, cx| {
                    crate::state::handle(cx).update(cx, |online, cx| online.start(None, cx))
                }),
        )
}

pub(super) fn variant_choices(_: &App) -> Vec<Choice> {
    Variant::ALL
        .iter()
        .map(|variant| Choice::new(variant.as_str(), text::variant_named(*variant).as_str()))
        .collect()
}
