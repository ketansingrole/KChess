use super::*;
use kchess_contracts::types::{OwnPicture, OwnPictureOf, PictureSquares, PiecesBy};
use kchess_domain::looks::{OWN_COLOURS, OWN_PICTURE, Whose};
use shakmaty::Role;

const ONE_PIXEL: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

fn picture(digit: char, squares: Option<PictureSquares>) -> OwnPicture {
    OwnPicture {
        id: format!("own-{}", digit.to_string().repeat(24)),
        base64: ONE_PIXEL.into(),
        squares,
    }
}

fn choose_the_file(settings: &mut Settings) {
    assert!(
        settings.app.cx().did_prompt_for_paths(),
        "no file was asked for"
    );
    let chosen = std::path::absolute("mine.png").expect("a path from the root on any system");
    settings
        .app
        .cx()
        .simulate_path_prompt_response(move |_| Some(vec![chosen]));
    settings.drawn(|_, _| ());
}

#[gpui_kit::test]
fn a_board_of_my_colours_takes_the_two_colours_picked(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::component::color_picker::ColorPickerEvent;
    let mut settings = open(cx);
    settings.reveal(Section::Appearance, "Board theme");
    settings.click("board-own-colours");
    assert_eq!(settings.selected("board-own-colours"), Some(true));
    settings.on_page(|page, _, cx| {
        for (picker, hex) in [
            (&page.own_colours.light, "#fafafa"),
            (&page.own_colours.dark, "#123456"),
        ] {
            let picked = ColorPickerEvent::Change(Some(kchess_ui::theme::hex(hex)));
            picker.update(cx, |_, cx| cx.emit(picked));
        }
    });
    settings.drawn(|_, _| ());
    let frontend = settings.settings().frontend;
    assert_eq!(frontend.board_theme, OWN_COLOURS);
    assert_eq!(frontend.own_board_light, "#fafafa");
    assert_eq!(frontend.own_board_dark, "#123456");
}

#[gpui_kit::test]
fn a_picture_with_its_own_squares_becomes_the_board_without_more_drawn_over_it(
    cx: &mut gpui_kit::TestAppContext,
) {
    let squares = PictureSquares {
        light: "#eeeeee".into(),
        dark: "#333333".into(),
        drawn: true,
    };
    let added = picture('a', Some(squares));
    let id = added.id.clone();
    let mut settings = open_with(cx, move |script| {
        script.on::<calls::AddOwnPicture>(move |asked| {
            assert_eq!(asked.of, OwnPictureOf::Board);
            Ok(added.clone())
        });
    });
    settings.reveal(Section::Appearance, "Board theme");
    settings.click("board-own-picture");
    choose_the_file(&mut settings);
    let frontend = settings.settings().frontend;
    assert_eq!(frontend.board_theme, OWN_PICTURE);
    assert_eq!(frontend.own_board_picture, id);
    assert!(!frontend.own_board_squares);
    settings.click("own-board-squares");
    assert!(settings.settings().frontend.own_board_squares);
}

#[gpui_kit::test]
fn each_piece_takes_another_set_a_picture_or_the_piece_set_again(
    cx: &mut gpui_kit::TestAppContext,
) {
    let added = picture('b', None);
    let id = added.id.clone();
    let mut settings = open_with(cx, move |script| {
        script.answer::<calls::AddOwnPicture>(added);
    });
    settings.reveal(Section::Appearance, "Each piece");
    settings.click("own-piece-white-bishop");
    settings.click("own-choice-celtic");
    let chosen = |settings: &mut Settings, whose| {
        settings
            .settings()
            .frontend
            .own_pieces
            .chosen(whose, Role::Bishop)
            .map(str::to_owned)
    };
    assert_eq!(
        chosen(&mut settings, Whose::White).as_deref(),
        Some("celtic")
    );
    assert_eq!(chosen(&mut settings, Whose::Black), None);
    settings.click("own-piece-picture");
    choose_the_file(&mut settings);
    assert_eq!(chosen(&mut settings, Whose::White), Some(id));
    settings.click("own-piece-reset");
    assert_eq!(chosen(&mut settings, Whose::White), None);
}

#[gpui_kit::test]
fn your_pieces_and_your_opponents_are_chosen_apart_from_white_and_black(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut settings = open(cx);
    settings.change(|s| {
        s.frontend
            .own_pieces
            .choose(Whose::White, Role::Knight, Some("pixel".into()));
        s.frontend.pieces_by = PiecesBy::Side;
    });
    settings.reveal(Section::Appearance, "Each piece");
    settings.click("own-piece-opponents-knight");
    settings.click("own-choice-fantasy");
    let pieces = settings.settings().frontend.own_pieces;
    assert_eq!(
        pieces.chosen(Whose::Opponents, Role::Knight),
        Some("fantasy")
    );
    assert_eq!(pieces.chosen(Whose::Yours, Role::Knight), None);
    assert_eq!(pieces.chosen(Whose::White, Role::Knight), Some("pixel"));
}
