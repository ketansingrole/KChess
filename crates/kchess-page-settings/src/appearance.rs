use super::*;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

pub(super) fn picture_width(width: Pixels) -> Pixels {
    width - rows::OPTION_INSET * 2.
}

fn piece_preview(set: &str, width: Pixels) -> impl IntoElement {
    let side = picture_width(width) / 2.;
    let square = |piece: Piece, color: Hsla, first: bool| {
        crate::widgets::bar_segment(div(), (first, !first), radii::SMALL)
            .size(side)
            .bg(color)
            .child(
                img(SharedString::from(kchess_ui_board::assets::preview(
                    &looks::piece_path(set, piece),
                )))
                .size(side)
                .object_fit(ObjectFit::Cover),
            )
    };
    h_flex()
        .rounded(radii::SMALL)
        .overflow_hidden()
        .child(square(
            Piece {
                color: Color::White,
                role: Role::Knight,
            },
            kchess_ui::theme::chess::light_square(),
            true,
        ))
        .child(square(
            Piece {
                color: Color::Black,
                role: Role::Queen,
            },
            kchess_ui::theme::chess::dark_square(),
            false,
        ))
}

fn board_swatch(surface: &looks::Surface, width: Pixels) -> impl IntoElement {
    div()
        .relative()
        .size(picture_width(width))
        .child(looks::surface_preview(surface, Corners::all(radii::SMALL)))
}

fn theme_preview(theme: &str, custom: &[AppTheme], dark: bool, width: Pixels) -> impl IntoElement {
    let colors = crate::theme::colors(theme, custom, dark);
    let color = |name: &str| {
        colors
            .get(name)
            .map(|value| crate::theme::hex(value))
            .unwrap_or_default()
    };
    let width = picture_width(width);
    let card_width = (width - px(14.)) * 0.7;
    h_flex()
        .w(width)
        .h(width * 10. / 16.)
        .items_end()
        .p(space::S_NUDGE)
        .rounded(radii::SMALL)
        .border_1()
        .border_color(color("--ui-border"))
        .bg(color("--ui-bg"))
        .child(
            v_flex()
                .w(card_width)
                .gap(space::XS)
                .p(space::XS)
                .rounded(px(2.))
                .bg(color("--ui-bg-elevated"))
                .child(
                    div()
                        .h(px(4.))
                        .w((card_width - px(10.)) * 0.8)
                        .rounded(px(2.))
                        .bg(color("--ui-text").opacity(kchess_ui::theme::fade::SUBDUED)),
                )
                .child(
                    div()
                        .h(px(4.))
                        .w((card_width - px(10.)) * 0.45)
                        .rounded(px(2.))
                        .bg(color("--ui-primary")),
                ),
        )
}

pub(super) fn theme_list(custom: &[AppTheme]) -> Vec<AppTheme> {
    let mut themes = vec![AppTheme {
        id: "kchess".into(),
        name: text::settings::KCHESS.into(),
        light: None,
        dark: None,
        custom: None,
    }];
    themes.extend(
        serde_json::from_value::<Vec<AppTheme>>(kchess_domain::theme::presets().clone())
            .unwrap_or_default(),
    );
    for theme in custom {
        let theme = AppTheme {
            custom: Some(true),
            ..theme.clone()
        };
        match themes.iter_mut().find(|known| known.id == theme.id) {
            Some(known) => *known = theme,
            None => themes.push(theme),
        }
    }
    themes
}

fn appearance_items() -> [(Appearance, kchess_ui::text::Message, Option<Icon>); 3] {
    APPEARANCES.map(|(appearance, label, glyph)| (appearance, label, Some(icon(glyph))))
}

fn piece_options(chosen: &str, item: Pixels, palette: &Palette) -> Vec<AnyElement> {
    looks::piece_sets()
        .iter()
        .map(|set| {
            let id = set.id.clone();
            option(
                SharedString::from(format!("piece-set-{}", set.id)),
                item,
                chosen == set.id,
                piece_preview(&set.id, item),
                set.name.clone(),
                None,
                move |cx| {
                    let id = id.clone();
                    crate::settings::change(cx, move |s| s.frontend.piece_set = id);
                },
                palette,
            )
            .into_any_element()
        })
        .collect()
}

fn board_options(chosen: &str, item: Pixels, palette: &Palette) -> Vec<AnyElement> {
    looks::boards()
        .iter()
        .map(|board| {
            let id = board.id.clone();
            option(
                SharedString::from(format!("board-{}", board.id)),
                item,
                chosen == board.id,
                board_swatch(&board.surface, item),
                board.name.clone(),
                None,
                move |cx| {
                    let id = id.clone();
                    crate::settings::change(cx, move |s| s.frontend.board_theme = id);
                },
                palette,
            )
            .into_any_element()
        })
        .collect()
}

fn look_rows(rows: Rows, settings: &SettingsFields, palette: &Palette) -> Rows {
    let frontend = &settings.frontend;
    rows.row(
        text::settings::BOARD_COORDINATES,
        None,
        choice(
            "coordinates",
            &items(&COORDINATES),
            frontend.coordinates,
            |s, value| s.frontend.coordinates = value,
            palette,
        ),
        Some(defaults::Reset::new(
            kchess_ui_app::settings::SettingKey::Coordinates,
            settings,
            |d| name_of(&COORDINATES, d.frontend.coordinates),
        )),
        palette,
    )
    .row(
        text::settings::PIECE_ANIMATION,
        None,
        choice(
            "animation",
            &items(&ANIMATIONS),
            frontend.piece_animation,
            |s, value| s.frontend.piece_animation = value,
            palette,
        ),
        Some(defaults::Reset::new(
            kchess_ui_app::settings::SettingKey::PieceAnimation,
            settings,
            |d| name_of(&ANIMATIONS, d.frontend.piece_animation),
        )),
        palette,
    )
    .row(
        text::settings::PIECE_NOTATION,
        None,
        choice(
            "notation",
            &items(&NOTATIONS),
            frontend.figurine_notation,
            |s, value| s.frontend.figurine_notation = value,
            palette,
        ),
        Some(defaults::Reset::new(
            kchess_ui_app::settings::SettingKey::FigurineNotation,
            settings,
            |d| name_of(&NOTATIONS, d.frontend.figurine_notation),
        )),
        palette,
    )
}

fn theme_picker(
    themes: &[AppTheme],
    custom: &[AppTheme],
    (dark, chosen): (bool, &str),
    (count, item): (usize, Pixels),
    palette: &Palette,
) -> impl IntoElement {
    let options = themes
        .iter()
        .map(|theme| {
            let id = theme.id.clone();
            option(
                SharedString::from(format!(
                    "{}-theme-{}",
                    if dark { "dark" } else { "light" },
                    theme.id
                )),
                item,
                chosen == theme.id,
                theme_preview(&theme.id, custom, dark, item),
                theme.name.clone(),
                (theme.custom == Some(true)).then_some("custom"),
                move |cx| {
                    let id = id.clone();
                    crate::settings::change(cx, move |s| {
                        if dark {
                            s.frontend.dark_theme = id;
                        } else {
                            s.frontend.light_theme = id;
                        }
                    });
                },
                palette,
            )
            .into_any_element()
        })
        .collect();
    grid(count, options)
}

pub(super) fn own_themes(
    dir: &str,
    problems: &[kchess_contracts::said::Said],
    palette: &Palette,
) -> Div {
    let dir = dir.to_string();
    v_flex()
        .gap(space::S)
        .child(
            h_flex()
                .gap(space::S)
                .flex_wrap()
                .child(
                    Button::new("open-themes")
                        .outline()
                        .icon(icon("folder-open"))
                        .label(text::settings::OPEN_THEMES_FOLDER)
                        .tooltip(SharedString::from(
                            text::settings::copy_template_json_there_edit_its(&dir),
                        ))
                        .on_click(move |_, _, cx| cx.open_with_system(Path::new(&dir))),
                )
                .child(
                    Button::new("reload-themes")
                        .outline()
                        .icon(icon("refresh-cw"))
                        .label(text::settings::RELOAD_THEMES)
                        .on_click(|_, _, cx| {
                            let handle = cx.global::<SettingsHandle>().0.clone();
                            crate::settings::reload(&handle, cx);
                        }),
                ),
        )
        .children(problems.iter().map(|problem| {
            div()
                .text_size(font::SMALL)
                .text_color(palette.warning)
                .child(format!("• {}", text::said(problem)))
        }))
}

impl SettingsPage {
    pub(super) fn appearance(
        &self,
        settings: &SettingsFields,
        window: &Window,
        palette: &Palette,
        cx: &App,
    ) -> Div {
        let frontend = &settings.frontend;
        let width = self.inner_width(window);
        let (count, item) = columns(width, OPTION_MIN, OPTION_GAP);
        let pieces = piece_options(&frontend.piece_set, item, palette);
        let boards = board_options(&frontend.board_theme, item, palette);
        let appearances = APPEARANCES.map(|(value, name, _)| (value, name));
        let rows = self
            .rows()
            .row(
                text::settings::THEME,
                None,
                choice(
                    "appearance",
                    &appearance_items(),
                    frontend.appearance,
                    |s, value| s.frontend.appearance = value,
                    palette,
                ),
                Some(defaults::Reset::new(
                    kchess_ui_app::settings::SettingKey::Appearance,
                    settings,
                    move |d| name_of(&appearances, d.frontend.appearance),
                )),
                palette,
            )
            .row(
                text::settings::INTERFACE_SIZE,
                Some(zoom_hint(cx).into()),
                widgets::setting_field(
                    Select::new(&self.zoom).accessibility_label(text::settings::INTERFACE_SIZE),
                ),
                None,
                palette,
            )
            .row(
                text::settings::LANGUAGE,
                None,
                language_choice(cx, palette),
                None,
                palette,
            )
            .switch("reduce-motion", settings, true, palette);
        look_rows(rows, settings, palette)
            .stacked(
                text::settings::PIECE_SET.as_str(),
                None,
                grid(count, pieces),
                Some(defaults::Reset::new(
                    kchess_ui_app::settings::SettingKey::PieceSet,
                    settings,
                    |d| {
                        looks::piece_sets()
                            .iter()
                            .find(|set| set.id == d.frontend.piece_set)
                            .map(|set| SharedString::from(set.name.clone()))
                            .unwrap_or_default()
                    },
                )),
                palette,
            )
            .stacked(
                text::settings::BOARD_THEME.as_str(),
                None,
                grid(count, boards),
                Some(defaults::Reset::new(
                    kchess_ui_app::settings::SettingKey::BoardTheme,
                    settings,
                    |d| {
                        looks::boards()
                            .iter()
                            .find(|board| board.id == d.frontend.board_theme)
                            .map(|board| SharedString::from(board.name.clone()))
                            .unwrap_or_default()
                    },
                )),
                palette,
            )
            .card(palette)
    }

    pub(super) fn themes(
        &self,
        settings: &SettingsFields,
        custom: &[AppTheme],
        own: Div,
        high_contrast: bool,
        window: &Window,
        palette: &Palette,
    ) -> Div {
        let frontend = &settings.frontend;
        let (count, item) = columns(self.inner_width(window), APP_THEME_MIN, OPTION_GAP);
        let themes = theme_list(custom);
        let system_hint =
            || high_contrast.then_some(text::settings::YOUR_SYSTEM_ASKS_FOR_MORE_CONTRAST.as_str());
        let appearances = APPEARANCES.map(|(value, name, _)| (value, name));
        let names: Vec<(String, SharedString)> = themes
            .iter()
            .map(|theme| (theme.id.clone(), theme.name.clone().into()))
            .collect();
        let theme_name = move |id: &str| {
            names
                .iter()
                .find(|(of, _)| of == id)
                .map(|(_, name)| name.clone())
                .unwrap_or_default()
        };
        let dark_name = theme_name.clone();
        self.rows()
            .row(
                text::settings::APPEARANCE,
                None,
                choice(
                    "theme-appearance",
                    &appearance_items(),
                    frontend.appearance,
                    |s, value| s.frontend.appearance = value,
                    palette,
                ),
                Some(defaults::Reset::new(
                    kchess_ui_app::settings::SettingKey::Appearance,
                    settings,
                    move |d| name_of(&appearances, d.frontend.appearance),
                )),
                palette,
            )
            .stacked(
                text::settings::LIGHT_MODE_THEME.as_str(),
                system_hint(),
                theme_picker(
                    &themes,
                    custom,
                    (false, &frontend.light_theme),
                    (count, item),
                    palette,
                ),
                Some(defaults::Reset::new(
                    kchess_ui_app::settings::SettingKey::LightTheme,
                    settings,
                    move |d| theme_name(&d.frontend.light_theme),
                )),
                palette,
            )
            .stacked(
                text::settings::DARK_MODE_THEME.as_str(),
                system_hint(),
                theme_picker(
                    &themes,
                    custom,
                    (true, &frontend.dark_theme),
                    (count, item),
                    palette,
                ),
                Some(defaults::Reset::new(
                    kchess_ui_app::settings::SettingKey::DarkTheme,
                    settings,
                    move |d| dark_name(&d.frontend.dark_theme),
                )),
                palette,
            )
            .stacked(
                text::settings::YOUR_OWN_THEMES.as_str(),
                None,
                own,
                None,
                palette,
            )
            .card(palette)
    }
}

fn language_choice(cx: &App, palette: &Palette) -> impl IntoElement {
    let choices: Vec<Option<text::Language>> = std::iter::once(None)
        .chain(text::Language::CHOOSABLE.map(Some))
        .collect();
    let chosen = kchess_ui_app::interface_language::chosen(cx);
    let selected = choices
        .iter()
        .position(|choice| *choice == chosen)
        .unwrap_or(0);
    let labels = choices
        .iter()
        .map(|choice| {
            let label = choice.map_or_else(
                || SharedString::from(text::settings::SYSTEM),
                |language| SharedString::from(language.own_name()),
            );
            (None, label)
        })
        .collect();
    widgets::setting_pills(
        "interface-language",
        labels,
        selected,
        move |index, _, cx| {
            if let Some(&choice) = choices.get(index) {
                kchess_ui_app::interface_language::choose(choice, cx);
            }
        },
        palette,
    )
}
