use super::*;

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
pub(super) fn crazyhouse() {
    let out = folder("crazyhouse");
    for (name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let profile = tempfile::tempdir().expect("a temporary profile");
        let (mut cx, window) = start(profile.path(), 1320., 880.);
        cx.update(|cx| crate::settings::change(cx, move |s| s.frontend.appearance = appearance));
        open(&mut cx, window, Page::Local);
        settle(&mut cx, window);
        cx.update_window(window, |_, window, cx| {
            let local = crate::shell::view::<crate::pages::local::LocalPage>(cx).expect("the page");
            local.update(cx, |local, cx| {
                let fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR[] w KQkq - 0 1";
                let setup = kchess_domain::variant::Setup {
                    variant: kchess_domain::variant::Variant::Crazyhouse,
                    fen: fen.into(),
                };
                local.replace_game(setup, None, window, cx);
                for uci in [
                    "e2e4", "d7d5", "e4d5", "d8d5", "b1c3", "d5a5", "f1b5", "c7c6", "b5c6",
                ] {
                    local.play(uci, cx);
                }
                local.play("b8c6", cx);
            });
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.update_window(window, |_, window, cx| {
            window.click("pocket-White-Pawn", cx)
        })
        .expect("the window");
        settle(&mut cx, window);
        shoot(&mut cx, window, out.join(format!("{name}.png")));
        finish(&mut cx);
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
pub(super) fn figurines() {
    let out = folder("figurines");
    for (name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let profile = tempfile::tempdir().expect("a temporary profile");
        let (mut cx, window) = start(profile.path(), 1320., 880.);
        cx.update(|cx| {
            crate::settings::change(cx, move |s| {
                s.frontend.appearance = appearance;
                s.frontend.figurine_notation = true;
            })
        });
        open(&mut cx, window, Page::Local);
        settle(&mut cx, window);
        cx.update_window(window, |_, _, cx| {
            let local = crate::shell::view::<crate::pages::local::LocalPage>(cx).expect("the page");
            local.update(cx, |local, cx| {
                for uci in [
                    "e2e4", "e7e5", "g1f3", "b8c6", "f1b5", "a7a6", "b5c6", "d7c6", "e1g1", "f7f6",
                    "d2d4", "c8g4", "d4e5", "d8d1", "f1d1",
                ] {
                    local.play(uci, cx);
                }
            });
        })
        .expect("the window");
        settle(&mut cx, window);
        shoot(&mut cx, window, out.join(format!("{name}-board.png")));
        open(&mut cx, window, Page::Settings);
        settle(&mut cx, window);
        shoot(&mut cx, window, out.join(format!("{name}-settings.png")));
        finish(&mut cx);
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
pub(super) fn computer_variant() {
    let out = folder("computer-variant");
    for (width, height) in [(1320., 880.), SIZES[0]] {
        let profile = tempfile::tempdir().expect("a temporary profile");
        let (mut cx, window) = start(profile.path(), width, height);
        open(&mut cx, window, Page::Computer);
        settle(&mut cx, window);
        cx.update_window(window, |_, window, cx| {
            let page =
                crate::shell::view::<crate::pages::computer::ComputerPage>(cx).expect("the page");
            page.update(cx, |page, cx| {
                let fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR[] w KQkq - 0 1";
                let setup = kchess_domain::variant::Setup {
                    variant: kchess_domain::variant::Variant::Crazyhouse,
                    fen: fen.into(),
                };
                page.start_from(setup, shakmaty::Color::White, window, cx);
            });
        })
        .expect("the window");
        settle(&mut cx, window);
        shoot(&mut cx, window, out.join(format!("{width}.png")));
        cx.update_window(window, |_, window, cx| {
            window.click(gpui_kit::ElementId::from("game-options"), cx);
        })
        .expect("the window");
        settle(&mut cx, window);
        shoot(&mut cx, window, out.join(format!("options-{width}.png")));
        finish(&mut cx);
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
pub(super) fn low_clock() {
    use crate::pages::local::LocalPage;
    let out = folder("low-clock");
    for (name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        let profile = tempfile::tempdir().expect("a temporary profile");
        let (mut cx, window) = start(profile.path(), 1320., 880.);
        cx.update(|cx| crate::settings::change(cx, move |s| s.frontend.appearance = appearance));
        open(&mut cx, window, Page::Local);
        wait_until_the_saved_game_is_resumed(&mut cx, window);
        cx.update_window(window, |_, window, cx| {
            let local = crate::shell::view::<LocalPage>(cx).expect("the page");
            local.update(cx, |local, cx| {
                let setup = kchess_domain::variant::Setup::standard();
                let clock = Some(kchess_domain::games::local::LocalClock::even(
                    kchess_domain::games::Clock {
                        minutes: 0.15,
                        increment: 0.,
                    },
                ));
                local.replace_game(setup, clock, window, cx);
                local.play("e2e4", cx);
            });
        })
        .expect("the window");
        settle(&mut cx, window);
        shoot(&mut cx, window, out.join(format!("{name}.png")));
        finish(&mut cx);
    }
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
pub(super) fn over_the_board() {
    use crate::pages::local::LocalPage;
    let out = folder("over-the-board");
    for (width, height) in SIZES {
        let profile = tempfile::tempdir().expect("a temporary profile");
        let (mut cx, window) = start(profile.path(), width, height);
        cx.update(|cx| crate::settings::change(cx, |s| s.frontend.appearance = Appearance::Dark));
        cx.update_window(window, |_, window, cx| {
            crate::shell::open(Page::Local, window, cx);
            let local = crate::shell::view::<LocalPage>(cx).expect("the page");
            local.update(cx, |local, cx| {
                let setup = kchess_domain::variant::Setup::standard();
                let clock = Some(kchess_domain::games::local::LocalClock::even(
                    kchess_domain::games::Clock {
                        minutes: 5.,
                        increment: 3.,
                    },
                ));
                local.replace_game(setup, clock, window, cx);
            });
        })
        .expect("the window");
        settle(&mut cx, window);
        cx.update(|cx| {
            let local = crate::shell::view::<LocalPage>(cx).expect("the page");
            local.update(cx, |local, cx| {
                local.play("e2e4", cx);
                local.play("e7e5", cx);
            });
        });
        for (index, mode) in ["board", "clock"].into_iter().enumerate() {
            cx.update_window(window, |_, window, cx| {
                window.click(("local-mode", index), cx);
            })
            .expect("the window");
            settle(&mut cx, window);
            shoot(&mut cx, window, out.join(format!("{width}-{mode}.png")));
        }
        if width >= 1024. {
            cx.update_window(window, |_, window, cx| {
                window.click(("local-mode", 0usize), cx);
            })
            .expect("the window");
            settle(&mut cx, window);
            cx.update_window(window, |_, window, cx| window.click("chevron-left", cx))
                .expect("the window");
            settle(&mut cx, window);
            shoot(&mut cx, window, out.join(format!("{width}-review.png")));
        }
        finish(&mut cx);
    }
}

const SUNSET: &str = "<svg xmlns='http://www.w3.org/2000/svg' width='400' height='400'>\
    <defs><linearGradient id='sky' x2='0.6' y2='1'><stop offset='0' stop-color='#f6d5a0'/>\
    <stop offset='.5' stop-color='#e79a8b'/><stop offset='1' stop-color='#7f86b8'/>\
    </linearGradient></defs><rect width='400' height='400' fill='url(#sky)'/></svg>";

const ROCKET: &str = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 100 100'>\
    <g stroke='#222' stroke-width='4' stroke-linejoin='round'>\
    <path d='M34 62L18 84L38 78ZM66 62L82 84L62 78Z' fill='#e4572e'/>\
    <path d='M50 6C70 24 72 54 62 80H38C28 54 30 24 50 6Z' fill='#fdfdfd'/>\
    <circle cx='50' cy='42' r='9' fill='#4ea5d9'/>\
    <path d='M43 82L50 96L57 82Z' fill='#ffc145'/></g></svg>";

fn add_picture(
    cx: &mut HeadlessAppContext,
    folder: &std::path::Path,
    drawing: &str,
    of: kchess_contracts::types::OwnPictureOf,
) -> String {
    let path = folder.join("drawing.svg");
    std::fs::write(&path, drawing).expect("the drawing");
    let added = cx.update(|cx| kchess_ui_board::own_pictures::add(&path, of, cx));
    cx.foreground_executor()
        .block_test(added)
        .expect("the picture is added")
        .id
}

fn play_the_italian(cx: &mut HeadlessAppContext, window: AnyWindowHandle) {
    use crate::pages::local::LocalPage;
    open(cx, window, Page::Local);
    wait_until_the_saved_game_is_resumed(cx, window);
    cx.update_window(window, |_, window, cx| {
        let local = crate::shell::view::<LocalPage>(cx).expect("the page");
        local.update(cx, |local, cx| {
            local.replace_game(kchess_domain::variant::Setup::standard(), None, window, cx);
        });
    })
    .expect("the window");
    settle(cx, window);
    cx.update(|cx| {
        let local = crate::shell::view::<LocalPage>(cx).expect("the page");
        local.update(cx, |local, cx| {
            for uci in [
                "e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "f8c5", "b1c3", "g8f6", "e1g1",
            ] {
                local.play(uci, cx);
            }
        });
    });
    settle(cx, window);
}

#[test]
#[ignore = "writes screenshots to KCHESS_SCREENSHOTS"]
pub(super) fn own_boards_and_pieces() {
    use kchess_contracts::types::{OwnPictureOf, PiecesBy};
    use kchess_domain::looks::{OWN_COLOURS, OWN_PICTURE, Whose};
    use shakmaty::Role;
    let out = folder("own-looks");
    for (name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        for width in [1320., 640.] {
            let profile = tempfile::tempdir().expect("a temporary profile");
            let (mut cx, window) = start(profile.path(), width, 1000.);
            let board = add_picture(&mut cx, profile.path(), SUNSET, OwnPictureOf::Board);
            let rocket = add_picture(&mut cx, profile.path(), ROCKET, OwnPictureOf::Piece);
            cx.update(|cx| {
                crate::settings::change(cx, move |s| {
                    s.frontend.appearance = appearance;
                    s.frontend.board_theme = OWN_COLOURS.into();
                    s.frontend.own_board_picture = board;
                    s.frontend.pieces_by = PiecesBy::Side;
                    for (whose, role, choice) in [
                        (Whose::Yours, Role::Knight, "fantasy"),
                        (Whose::Yours, Role::Bishop, rocket.as_str()),
                        (Whose::Yours, Role::Queen, "spatial"),
                        (Whose::Opponents, Role::Bishop, "celtic"),
                        (Whose::Opponents, Role::Knight, "pixel"),
                    ] {
                        let choice = Some(choice.to_owned());
                        s.frontend.own_pieces.choose(whose, role, choice);
                    }
                })
            });
            let shoot = |cx: &mut HeadlessAppContext, view: &str| {
                settle(cx, window);
                shoot(cx, window, out.join(format!("{name}-{width}-{view}.png")));
            };
            play_the_italian(&mut cx, window);
            shoot(&mut cx, "colours");
            cx.update(|cx| {
                crate::settings::change(cx, |s| s.frontend.board_theme = OWN_PICTURE.into())
            });
            shoot(&mut cx, "picture");
            for (row, view, board) in [
                ("Board theme", "boards-picture", OWN_PICTURE),
                ("Board theme", "boards", OWN_COLOURS),
                ("Each piece", "pieces", OWN_COLOURS),
            ] {
                cx.update(|cx| {
                    crate::settings::change(cx, |s| s.frontend.board_theme = board.into())
                });
                cx.update_window(window, |_, window, cx| {
                    let section = crate::pages::settings::Section::Appearance;
                    crate::shell::open_settings_at(section, row, window, cx)
                })
                .expect("the window");
                shoot(&mut cx, view);
            }
            cx.update_window(window, |_, window, cx| {
                window.click("own-piece-yours-bishop", cx)
            })
            .expect("the window");
            shoot(&mut cx, "choices");
            finish(&mut cx);
        }
    }
}
