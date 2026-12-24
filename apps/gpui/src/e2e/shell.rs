use super::Harness;
use gpui_kit::test::TestQueryExt as _;

#[gpui_kit::test]
fn quitting_during_a_live_game_asks_first(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.wait_for("the startup check to finish", |_, cx| {
        crate::online::handle(cx).read(cx).phase() != crate::online::Phase::Checking
    });
    app.core_game_at(1_000, &[]);
    app.with_window(|window, cx| {
        use gpui_kit::test::TestWindowExt as _;
        assert!(crate::online::live_game_on(cx), "on");
        window.press("secondary-q", cx);
    });
    app.cx.run_until_parked();
    assert!(app.cx.has_pending_prompt(), "asked before quitting");
    app.cx.simulate_prompt_answer("Cancel");
    app.cx.run_until_parked();
    assert!(!app.cx.has_pending_prompt());
    app.open("Home");
    app.find("home-play");
}
#[gpui_kit::test]
fn the_top_bar_names_the_page_and_goes_back_and_forward(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    let title = |app: &mut Harness| app.find("page-title").label().map(str::to_string);
    assert_eq!(title(&mut app).as_deref(), Some("Home"));
    assert!(!app.enabled("go-back"));
    app.open("Puzzles");
    app.wait_for("the title to name the page and its tab", |window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window
            .try_find("page-title")
            .and_then(|title| title.label().map(|label| label.starts_with("Puzzles › ")))
            .unwrap_or(false)
    });
    assert!(app.enabled("go-back"));
    app.click("go-back");
    app.wait_for_page(crate::pages::Page::Dashboard);
    assert_eq!(title(&mut app).as_deref(), Some("Home"));
    assert!(app.enabled("go-forward"));
    app.click("go-forward");
    app.wait_for_page(crate::pages::Page::Puzzles);
}

#[gpui_kit::test]
fn the_search_box_stays_at_the_windows_centre_as_the_sidebar_folds(
    cx: &mut gpui_kit::TestAppContext,
) {
    use gpui_kit::{px, size};
    let mut app = Harness::start(cx);
    app.cx
        .simulate_window_resize(app.window, size(px(1280.), px(800.)));
    let sidebar = |window: &gpui_kit::Window| {
        use gpui_kit::test::TestWindowExt as _;
        window.find("sidebar").bounds().size.width
    };
    let open = app.with_window(|window, _| sidebar(window));
    let centred = |window: &gpui_kit::Window| {
        use gpui_kit::test::TestWindowExt as _;
        let search = window.find("topbar-search").bounds();
        let middle = search.left() + search.size.width / 2.;
        (middle - window.viewport_size().width / 2.).abs() <= px(1.)
    };
    app.wait_for("the search box at the window's centre", |window, _| {
        centred(window)
    });
    app.click("sidebar-toggle");
    app.wait_for(
        "the folded sidebar and the search box still centred",
        |window, _| sidebar(window) < open && centred(window),
    );
}

#[gpui_kit::test]
fn help_opens_at_an_article_quick_pick_finds(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.press("secondary-k");
    app.type_text("?storm");
    super::palette::wait_for_first(&mut app, "Puzzles: Train, Sets, Storm, Streak and Rush");
    app.press("enter");
    app.wait_for("the puzzles article", |window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window.try_find("help-article").is_some_and(|article| {
            article.label() == Some("Puzzles: Train, Sets, Storm, Streak and Rush")
        })
    });
    let first = app.find(("help-topic", 0usize)).bounds().left();
    assert_eq!(app.find(("help-topic", 1usize)).bounds().left(), first);
}

#[gpui_kit::test]
fn the_close_key_closes_settings_not_the_window(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Puzzles");
    app.press("secondary-,");
    app.find(super::SETTINGS_SHOWN);
    app.press("secondary-w");
    app.wait_gone(super::SETTINGS_SHOWN);
    let shown = app.cx.update(|cx| crate::shell::current_page(cx));
    assert_eq!(shown, Some(crate::pages::Page::Puzzles));
    assert_eq!(app.cx.update(|cx| cx.windows().len()), 1);
}

#[gpui_kit::test]
fn the_menus_follow_the_window(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Puzzles");
    let state = |app: &mut Harness| app.cx.update(|cx| crate::menu::menu_state(cx));
    assert_eq!(state(&mut app).page, Some(crate::pages::Page::Puzzles));
    assert!(state(&mut app).sidebar_shown);
    assert!(state(&mut app).can_go_back);
    app.press(if cfg!(target_os = "macos") {
        "ctrl-cmd-s"
    } else {
        "ctrl-b"
    });
    assert!(!state(&mut app).sidebar_shown);
}

#[gpui_kit::test]
fn the_menu_button_lists_the_menus(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    if !crate::primary_menu::SHOWN {
        assert!(!app.shows("primary-menu"));
        return;
    }
    app.press("f10");
    app.wait_for("the menus listed", |window, _| {
        window.try_find_by_label("Help").is_some() && window.try_find_by_label("Edit").is_some()
    });
    app.press("escape");
    app.wait_for("the menus closed", |window, _| {
        window.try_find_by_label("Help").is_none()
    });
}

#[gpui_kit::test]
fn alt_and_a_menus_letter_open_it_and_an_items_letter_chooses_it(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut app = Harness::start(cx);
    if !crate::primary_menu::SHOWN {
        return;
    }
    app.press("alt-h");
    app.wait_for("the Help menu", |window, _| {
        window.try_find_by_label("Keyboard Shortcuts").is_some()
            && window.try_find_by_label("Edit").is_none()
    });
    app.press("s");
    app.wait_for("the shortcuts", |window, cx| {
        use gpui_kit::component::WindowExt as _;
        window.has_active_dialog(cx) && window.try_find_by_label("Keyboard Shortcuts").is_none()
    });
    app.press("escape");
    app.press("f10");
    app.press("v");
    app.wait_for("View from the menus by its letter", |window, _| {
        window.try_find_by_label("Zoom In").is_some()
    });
}

#[gpui_kit::test]
fn every_page_is_reached_from_the_sidebar_the_go_menu_and_quick_pick(
    cx: &mut gpui_kit::TestAppContext,
) {
    use crate::pages::{Page, PageExt as _};
    let mut app = Harness::start(cx);
    let menus = crate::menu::menus(&crate::menu::MenuState::default());
    let go: Vec<String> = menus
        .iter()
        .filter(|menu| menu.name == "Go")
        .flat_map(|menu| &menu.items)
        .filter_map(|item| match item {
            gpui_kit::MenuItem::Action { name, .. } => Some(name.to_string()),
            _ => None,
        })
        .collect();
    let picked = app.with_window(|_, cx| crate::palette::place_labels(cx));
    let shown_in_groups = crate::shell::nav_groups()
        .iter()
        .map(|(_, pages)| pages.len())
        .sum::<usize>();
    assert_eq!(shown_in_groups, Page::in_sidebar().count());
    for page in Page::in_sidebar() {
        let label = page.info().label.as_str();
        assert!(
            go.iter().any(|name| name == label),
            "{label} in the Go menu"
        );
        assert!(
            picked.iter().any(|place| place == label),
            "{label} in Quick Pick: {picked:?}"
        );
        app.open(label);
        app.wait_for(label, |_, cx| crate::shell::current_page(cx) == Some(page));
    }
}

#[gpui_kit::test]
fn numbered_destinations_stay_stable_when_books_is_in_train(cx: &mut gpui_kit::TestAppContext) {
    use crate::pages::Page;
    let mut app = Harness::start(cx);
    for (key, page) in [
        ("secondary-7", Page::Analysis),
        ("secondary-8", Page::History),
        ("secondary-9", Page::Studies),
    ] {
        app.press(key);
        app.wait_for(key, |_, cx| crate::shell::current_page(cx) == Some(page));
    }
}

#[gpui_kit::test]
fn an_error_stays_and_is_kept_in_the_notification_centre(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.with_window(|window, cx| {
        kchess_ui_app::notifications::error(
            Some("Could not export the game"),
            "The disk is full.",
            window,
            cx,
        )
    });
    app.wait_for("the error to be kept", |_, cx| {
        crate::notifications::centre::handle(cx)
            .read(cx)
            .entries()
            .iter()
            .any(|entry| entry.title == "Could not export the game")
    });
}

#[gpui_kit::test]
fn a_notifications_more_button_is_reached_by_tab_and_offers_its_actions(
    cx: &mut gpui_kit::TestAppContext,
) {
    use gpui_kit::test::TestWindowExt as _;
    let mut app = Harness::start(cx);
    app.with_window(|_, cx| {
        kchess_ui_app::notifications::record(
            kchess_contracts::types::NotificationInputFields {
                title: "Could not export the game".into(),
                body: "The disk is full.".into(),
                link: kchess_contracts::types::NotificationLink::None,
                read: false,
                key: None,
            },
            cx,
        )
    });
    let entry = |app: &mut Harness| {
        app.with_window(|_, cx| {
            crate::notifications::centre::handle(cx)
                .read(cx)
                .entries()
                .iter()
                .find(|entry| entry.title == "Could not export the game")
                .cloned()
        })
    };
    app.wait_for("the error to be kept", |_, cx| {
        crate::notifications::centre::handle(cx)
            .read(cx)
            .entries()
            .iter()
            .any(|entry| entry.title == "Could not export the game" && !entry.read)
    });
    let id = entry(&mut app).expect("the error").id;
    let more = format!("notification-more-{id}");
    app.click("notifications-button");
    app.find(more.clone());
    let reached = (0..20).any(|_| {
        app.press("tab");
        app.with_window(|window, _| {
            window
                .try_find(more.clone())
                .and_then(|button| button.focused())
                == Some(true)
        })
    });
    assert!(reached, "Tab never reached the notification's More actions");
    app.press("enter");
    app.click_label("Mark as read");
    app.wait_for("the error read", |_, cx| {
        crate::notifications::centre::handle(cx)
            .read(cx)
            .entries()
            .iter()
            .any(|entry| entry.title == "Could not export the game" && entry.read)
    });
    app.click(more.clone());
    app.press("up");
    app.press("enter");
    app.wait_for("the error dismissed", |_, cx| {
        !crate::notifications::centre::handle(cx)
            .read(cx)
            .entries()
            .iter()
            .any(|entry| entry.title == "Could not export the game")
    });
}

#[gpui_kit::test]
fn f6_moves_between_the_sidebar_and_the_page(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Puzzles");
    let page_has_keys = |app: &mut Harness| {
        app.with_window(|window, cx| crate::shell::page_holds_focus(window, cx))
    };
    assert!(page_has_keys(&mut app));
    app.press("f6");
    assert!(!page_has_keys(&mut app));
    app.press("f6");
    assert!(page_has_keys(&mut app));
}

#[gpui_kit::test]
fn tab_reaches_settings_at_the_foot_of_the_sidebar(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let mut app = Harness::start(cx);
    app.find("settings");
    let reached = (0..80).any(|_| {
        app.press("tab");
        app.with_window(|window, _| {
            window
                .try_find("settings")
                .and_then(|settings| settings.focused())
                == Some(true)
        })
    });
    assert!(
        reached,
        "Tab never reached Settings in the sidebar's footer"
    );
    app.press("enter");
    app.find(super::SETTINGS_SHOWN);
}

#[gpui_kit::test]
fn a_sidebar_row_opens_its_page_or_its_help_from_its_menu(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    let (group, row) = crate::shell::nav_groups()
        .iter()
        .enumerate()
        .find_map(|(group, (_, pages))| {
            Some((
                group,
                pages
                    .iter()
                    .position(|page| *page == crate::pages::Page::Computer)?,
            ))
        })
        .expect("the computer's row");
    app.right_click(format!("{group}-{row}"));
    app.click_label("Help: Playing the computer");
    app.wait_for("the computer's article", |window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window
            .try_find("help-article")
            .is_some_and(|article| article.label() == Some("Playing the computer"))
    });
}

#[gpui_kit::test]
fn shift_f10_opens_the_menu_of_the_sidebar_row_chosen_by_the_arrows(
    cx: &mut gpui_kit::TestAppContext,
) {
    use gpui_kit::test::TestWindowExt as _;
    let mut app = Harness::start(cx);
    let (group, row) = crate::shell::nav_groups()
        .iter()
        .enumerate()
        .find_map(|(group, (_, pages))| {
            Some((
                group,
                pages
                    .iter()
                    .position(|page| *page == crate::pages::Page::Computer)?,
            ))
        })
        .expect("the computer's row");
    app.find(group);
    let reached = (0..80).any(|_| {
        app.press("tab");
        app.with_window(|window, _| {
            window.try_find(group).and_then(|menu| menu.focused()) == Some(true)
        })
    });
    assert!(
        reached,
        "Tab never reached the computer's group in the sidebar"
    );
    app.press("home");
    for _ in 0..row {
        app.press("down");
    }
    app.press("shift-f10");
    app.click_label("Help: Playing the computer");
    app.wait_for("the computer's article", |window, _| {
        window
            .try_find("help-article")
            .is_some_and(|article| article.label() == Some("Playing the computer"))
    });
}

#[gpui_kit::test]
fn help_opens_at_the_shown_pages_article(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Puzzles");
    app.wait_for_page(crate::pages::Page::Puzzles);
    app.with_window(|window, cx| window.dispatch_action(Box::new(crate::help::ShowHelp), cx));
    app.wait_for("the puzzles article", |window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window.try_find("help-article").is_some_and(|article| {
            article.label() == Some("Puzzles: Train, Sets, Storm, Streak and Rush")
        })
    });
}

#[gpui_kit::test]
fn a_problem_report_saves_what_happened_with_the_diagnostics(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.with_window(|window, cx| {
        window.dispatch_action(Box::new(crate::report::ReportProblem), cx)
    });
    app.find("report");
    app.fill_in_dialog("What happened", "The clock stopped after a premove");
    app.click("report-save");
    app.wait_for_save_dialog();
    let folder = tempfile::tempdir().expect("a folder to save in");
    let path = folder.path().join("report.json");
    let chosen = path.clone();
    app.cx.simulate_new_path_selection(move |_| Some(chosen));
    app.find("report-saved");
    app.find("report-open-issue");
    let saved = std::fs::read_to_string(&path).expect("the saved report");
    let report: serde_json::Value = serde_json::from_str(&saved).expect("JSON");
    assert_eq!(report["problem"], "The clock stopped after a premove");
    assert_eq!(report["client"], "gpui");
    assert!(report["logs"].is_array());
}

#[gpui_kit::test]
fn holding_the_shortcut_modifier_reveals_pages_and_search(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::{InputEvent as _, Modifiers, ModifiersChangedEvent};
    let mut app = Harness::start(cx);
    let modifier = |app: &mut Harness, down: bool| {
        app.with_window(|window, cx| {
            let modifiers = if down {
                Modifiers::secondary_key(cx)
            } else {
                Modifiers::default()
            };
            window.dispatch_event(
                ModifiersChangedEvent {
                    modifiers,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
        });
        app.cx.run_until_parked();
    };
    let hold = std::time::Duration::from_millis(310);
    assert!(!app.shows("search-shortcut"));
    modifier(&mut app, true);
    assert!(!app.shows("held-shortcuts"));
    assert!(!app.shows("search-shortcut"));
    modifier(&mut app, false);
    app.cx.executor().advance_clock(hold);
    assert!(!app.shows("held-shortcuts"));
    assert!(!app.shows("search-shortcut"));
    modifier(&mut app, true);
    app.cx.executor().advance_clock(hold);
    app.find("held-shortcuts");
    assert!(
        app.find("search-shortcut")
            .label()
            .unwrap()
            .to_uppercase()
            .contains('K')
    );
    assert!(
        app.find(("page-shortcut", 1usize))
            .label()
            .unwrap()
            .contains('1')
    );
    modifier(&mut app, false);
    assert!(!app.shows("held-shortcuts"));
    assert!(!app.shows("search-shortcut"));
    assert!(!app.shows(("page-shortcut", 1usize)));
    app.with_window(crate::shell::toggle_sidebar);
    modifier(&mut app, true);
    app.cx.executor().advance_clock(hold);
    app.find(("page-shortcut", 1usize));
    app.press("secondary-k");
    app.find("palette-prefixes");
    assert!(!app.shows("held-shortcuts"));
    assert!(!app.shows("search-shortcut"));
}
#[gpui_kit::test]
fn the_sidebar_marks_the_live_game_from_the_cores_facts(cx: &mut gpui_kit::TestAppContext) {
    use crate::pages::PageExt as _;
    let mut app = Harness::start(cx);
    app.wait_for("the startup check to finish", |_, cx| {
        crate::online::handle(cx).read(cx).phase() != crate::online::Phase::Checking
    });
    let online = crate::pages::Page::Online.info().label;
    let named = |app: &mut Harness, label: String| {
        app.wait_for(&label.clone(), move |window, _| {
            window.try_find_by_label(&label).is_some()
        });
    };
    app.core_game_at(1_000, &[]);
    named(&mut app, kchess_ui::text::page_your_move(online));
    app.core_game_at(1_001, &["e2e4"]);
    named(&mut app, kchess_ui::text::page_game_in_progress(online));
}
#[gpui_kit::test]
fn going_to_the_background_says_it_is_still_running_only_the_first_time(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut app = Harness::start(cx);
    let told = |app: &mut Harness| {
        app.cx.run_until_parked();
        app.cx
            .shown_system_notifications()
            .iter()
            .filter(|shown| {
                shown.title.as_ref() == kchess_ui::text::app::KCHESS_IS_STILL_RUNNING.as_str()
            })
            .count()
    };
    app.cx.update(crate::background::went_to_background);
    assert_eq!(told(&mut app), 1);
    app.cx.update(crate::background::went_to_background);
    assert_eq!(told(&mut app), 1);
    app = app.restart();
    app.cx.update(crate::background::went_to_background);
    assert_eq!(told(&mut app), 0);
}
