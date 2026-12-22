use super::*;

pub(super) fn tile(
    id: &'static str,
    glyph: Icon,
    label: Message,
    page: Page,
    palette: &Palette,
) -> impl IntoElement {
    h_flex()
        .id(id)
        .test_support()
        .role(Role::Button)
        .keyboard_focus(palette.primary)
        .aria_label(label)
        .flex_1()
        .flex_basis(TILE)
        .min_w_0()
        .h(TILE_HEIGHT)
        .gap(space::M)
        .px(space::M)
        .rounded(radii::BOX)
        .border_1()
        .bg(palette.elevated)
        .border_color(palette.border)
        .text_color(palette.highlighted)
        .cursor_pointer()
        .pressable_tile(palette)
        .on_click(move |_, window, cx| kchess_ui_nav::shell::open(page, window, cx))
        .child(
            div()
                .flex_none()
                .size(px(32.))
                .rounded(radii::BOX)
                .bg(palette.accented)
                .flex()
                .items_center()
                .justify_center()
                .child(glyph.size(icon_size::MEDIUM).text_color(palette.toned)),
        )
        .child(div().min_w_0().truncate().text_label().child(label))
}

pub(super) fn tiles(per_row: usize, palette: &Palette) -> Div {
    let tiles = [
        tile(
            "home-puzzles",
            icon("puzzle"),
            text::PUZZLES,
            Page::Puzzles,
            palette,
        )
        .into_any_element(),
        tile(
            "home-analysis",
            icon("microscope"),
            text::ANALYSIS_BOARD,
            Page::Analysis,
            palette,
        )
        .into_any_element(),
        tile(
            "home-local",
            icon("swords"),
            text::OVER_THE_BOARD,
            Page::Local,
            palette,
        )
        .into_any_element(),
        tile(
            "home-online",
            icon("globe"),
            text::PLAY_ON_LICHESS,
            Page::Online,
            palette,
        )
        .into_any_element(),
    ];
    let mut tiles = tiles.into_iter().peekable();
    let mut rows = Vec::new();
    while tiles.peek().is_some() {
        rows.push(h_flex().gap(GAP).children(tiles.by_ref().take(per_row)));
    }
    v_flex().gap(GAP).children(rows)
}

pub(super) fn today_card(today: &Today, palette: &Palette) -> Div {
    let row = |id: ElementId, label: String, count: String, open: Opens| {
        h_flex()
            .id(id)
            .test_support()
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(format!("{label}: {count}"))
            .gap(space::M)
            .px(space::M)
            .py(space::S)
            .rounded(radii::BOX)
            .text_size(font::BODY)
            .cursor_pointer()
            .pressable(palette)
            .on_click(move |_, window, cx| open(window, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(label),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(palette.text_muted)
                    .font_features(widgets::tabular())
                    .child(count),
            )
    };
    let repertoires = today.repertoires.iter().enumerate().map(|(index, due)| {
        let (study, color) = (due.study.clone(), due.color);
        let side = if color == Color::White {
            text::SIDE_WHITE
        } else {
            text::SIDE_BLACK
        };
        row(
            ("home-due-repertoire", index).into(),
            format!("{} · {side}", due.name),
            text::lines_count(text::Count(due.due as u64)),
            Box::new(move |window, cx| {
                kchess_ui_nav::link::follow(
                    Link::ReviewStudy {
                        study: study.clone(),
                        color,
                    },
                    window,
                    cx,
                )
            }),
        )
    });
    let mistakes = (today.mistakes > 0).then(|| {
        row(
            "home-due-mistakes".into(),
            text::YOUR_MISTAKES.to_string(),
            text::positions_count(text::Count(today.mistakes as u64)),
            Box::new(|window, cx| kchess_ui_nav::link::follow(Link::Mistakes, window, cx)),
        )
    });
    let endgames = (today.endgames > 0).then(|| {
        row(
            "home-due-endgames".into(),
            text::MISSED_ENDGAMES.to_string(),
            text::endgames_count(text::Count(today.endgames as u64)),
            Box::new(|window, cx| kchess_ui_nav::link::follow(Link::MissedEndgames, window, cx)),
        )
    });
    let puzzles = (!today.puzzles.is_empty()).then(|| {
        let due = today.puzzles.clone();
        row(
            "home-due-puzzles".into(),
            text::MISSED_PUZZLES.to_string(),
            text::puzzles_count(due.len().into()),
            Box::new(move |window, cx| {
                kchess_ui_nav::link::follow(Link::ReviewPuzzles(due.clone()), window, cx)
            }),
        )
    });
    widgets::card(palette)
        .min_w_0()
        .gap(space::XS)
        .child(
            div()
                .mb(space::XS)
                .child(widgets::heading(text::TODAYS_PRACTICE, palette)),
        )
        .child(
            v_flex()
                .mx(-space::M)
                .children(repertoires)
                .children(mistakes)
                .children(endgames)
                .children(puzzles),
        )
}

pub(super) fn recent_card(games: Vec<PlayedGame>, palette: &Palette) -> Div {
    widgets::card(palette)
        .flex_1()
        .min_w_0()
        .gap(space::XS)
        .child(
            h_flex()
                .justify_between()
                .mb(space::XS)
                .child(widgets::heading(text::YOUR_GAMES, palette))
                .child(view_all("home-view-all").on_click(|_, window, cx| {
                    kchess_ui_nav::shell::open(Page::History, window, cx)
                })),
        )
        .child(
            v_flex()
                .mx(-space::M)
                .children(games.into_iter().enumerate().map(|(index, game)| {
                    let id = game.id.clone();
                    h_flex()
                        .id(("home-game", index))
                        .test_support()
                        .role(Role::Button)
                        .keyboard_focus(palette.primary)
                        .aria_label(game_label(&game))
                        .gap(space::M)
                        .px(space::M)
                        .py(space::S)
                        .rounded(radii::BOX)
                        .text_size(font::BODY)
                        .cursor_pointer()
                        .pressable(palette)
                        .on_click(move |_, window, cx| {
                            kchess_ui_nav::link::follow(Link::PlayedGame(id.clone()), window, cx)
                        })
                        .child(
                            div()
                                .id(("home-game-outcome", index))
                                .test_support()
                                .flex_none()
                                .child(kchess_ui_board::game_rows::badge(
                                    game.outcome(),
                                    Some(kchess_ui_board::game_rows::BADGE_WIDTH),
                                    palette,
                                )),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(kchess_ui_board::game_rows::opponent(&game)),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_align_end()
                                .text_color(palette.text_muted)
                                .child(game_detail(&game)),
                        )
                        .child(
                            div()
                                .w(px(52.))
                                .flex_none()
                                .text_align_end()
                                .text_color(palette.text_muted)
                                .child(short_date(game.started_at)),
                        )
                })),
        )
}

pub(super) fn no_recent_games(palette: &Palette) -> Div {
    widgets::card(palette)
        .flex_1()
        .min_w_0()
        .gap(space::XS)
        .child(widgets::heading(text::RECENT_GAMES, palette))
        .child(
            v_flex()
                .flex_1()
                .justify_center()
                .py(space::XXL)
                .child(widgets::empty_state(
                    icon("history"),
                    text::NO_GAMES_YET,
                    text::NO_GAMES_YET_DETAIL,
                    palette,
                )),
        )
}

pub(super) fn start_card(cx: &App, palette: &Palette) -> Div {
    let row = |glyph: &'static str, title: SharedString, line: SharedString, action: AnyElement| {
        h_flex()
            .flex_wrap()
            .items_center()
            .gap(space::M)
            .py(space::S_NUDGE)
            .child(icon(glyph).size(icon_size::NAV).text_color(palette.toned))
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(180.))
                    .child(div().text_label().child(title))
                    .child(
                        div()
                            .text_size(font::BODY)
                            .text_color(palette.text_muted)
                            .child(line),
                    ),
            )
            .child(action)
    };
    let open = |id: &'static str, label: Message, page: Page| {
        Button::new(id)
            .outline()
            .small()
            .label(label)
            .on_click(move |_, window, cx| kchess_ui_nav::shell::open(page, window, cx))
            .into_any_element()
    };
    widgets::card(palette)
        .flex_1()
        .min_w_0()
        .gap(space::XS)
        .child(
            div()
                .mb(space::XS)
                .child(widgets::heading(text::START_HERE, palette)),
        )
        .child(row(
            "cpu",
            text::PLAY_THE_COMPUTER.text(),
            text::START_COMPUTER_DETAIL.text(),
            open("home-start-computer", text::PLAY, Page::Computer),
        ))
        .child(row(
            "puzzle",
            text::SOLVE_PUZZLES.text(),
            text::solve_puzzles_detail(widgets::format_bytes(PUZZLE_DATABASE_BYTES)).into(),
            open("home-start-puzzles", text::PUZZLES, Page::Puzzles),
        ))
        .child(row(
            "globe",
            text::CONNECT_LICHESS.text(),
            text::CONNECT_LICHESS_DETAIL.text(),
            widgets::connect_lichess("home-connect", cx)
                .outline()
                .small()
                .into_any_element(),
        ))
}

pub(super) fn connect_card(cx: &App, palette: &Palette) -> Div {
    widgets::card(palette).py(space::L).child(
        h_flex()
            .flex_wrap()
            .items_center()
            .gap(space::L)
            .child(
                div()
                    .flex_none()
                    .size(px(36.))
                    .rounded(radii::BOX)
                    .bg(palette.accented)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        icon("chart-line")
                            .size(icon_size::NAV)
                            .text_color(palette.toned),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(200.))
                    .child(widgets::heading(text::LICHESS, palette))
                    .child(
                        div()
                            .text_size(font::BODY)
                            .text_color(palette.text_muted)
                            .child(text::LICHESS_DETAIL),
                    ),
            )
            .child(widgets::connect_lichess("home-connect", cx).outline()),
    )
}

pub(super) fn play_button(unfinished: bool) -> Button {
    let (id, glyph, label) = if unfinished {
        ("home-continue", "play", text::CONTINUE)
    } else {
        ("home-play", "bot", text::PLAY_THE_COMPUTER)
    };
    Button::new(id)
        .primary()
        .icon(icon(glyph))
        .label(label)
        .on_click(|_, window, cx| kchess_ui_nav::shell::open(Page::Computer, window, cx))
}
