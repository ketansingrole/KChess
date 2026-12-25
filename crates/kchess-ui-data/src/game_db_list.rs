use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::types::{GameDbRow, GameDbStructure, GameDbTheme};
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

use crate::theme::{Palette, radii};
use crate::widgets::{KeyboardFocus as _, Pressable as _};

const END_SLOT_WIDTH: f32 = 24.;

pub const fn theme_name(theme: GameDbTheme) -> text::Message {
    match theme {
        GameDbTheme::SpaceAdvantage => text::database::SPACE_ADVANTAGE,
        GameDbTheme::StrongSquare => text::database::STRONG_SQUARE,
        GameDbTheme::PassedPawn => text::database::PASSED_PAWN,
        GameDbTheme::BishopPair => text::database::BISHOP_PAIR,
        GameDbTheme::OpenFile => text::database::OPEN_FILE,
        GameDbTheme::RookOnSeventh => text::database::ROOK_ON_THE_SEVENTH,
        GameDbTheme::KingAttack => text::database::ATTACK_ON_THE_KING,
        GameDbTheme::ExchangeDown => text::database::EXCHANGE_DOWN,
        GameDbTheme::OppositeCastling => text::database::OPPOSITE_CASTLING,
        GameDbTheme::OppositeBishops => text::database::OPPOSITE_COLOURED_BISHOPS,
        GameDbTheme::QueenlessMiddlegame => text::database::QUEENLESS_MIDDLEGAME,
    }
}

pub const fn structure_name(structure: GameDbStructure) -> text::Message {
    match structure {
        GameDbStructure::IsolatedQueenPawn => text::database::ISOLATED_QUEEN_PAWN,
        GameDbStructure::HangingPawns => text::database::HANGING_PAWNS,
        GameDbStructure::Carlsbad => text::database::CARLSBAD,
        GameDbStructure::MaroczyBind => text::database::MAROCZY_BIND,
        GameDbStructure::Stonewall => text::database::STONEWALL,
    }
}

fn column(width: f32) -> Div {
    div().w(px(width)).flex_none().truncate()
}

pub fn head(narrow: bool, palette: &Palette) -> Div {
    h_flex()
        .px(space::M)
        .pb(space::S)
        .gap(space::M)
        .text_size(font::CAPTION)
        .font_weight(FontWeight::MEDIUM)
        .text_color(palette.text_muted)
        .child(div().flex_1().child(text::SIDE_WHITE.heading()))
        .child(div().flex_1().child(text::SIDE_BLACK.heading()))
        .child(column(64.).child(text::history::RESULT.heading()))
        .when(!narrow, |head| {
            head.child(div().flex_1().child(text::database::EVENT.heading()))
                .child(column(84.).child(text::history::DATE.heading()))
                .child(column(44.).child("ECO"))
                .child(
                    column(52.)
                        .text_align_end()
                        .child(text::history::MOVES.heading()),
                )
        })
        .child(div().w(px(END_SLOT_WIDTH)).flex_none())
}

pub fn row(
    id: impl Into<ElementId>,
    game: &GameDbRow,
    narrow: bool,
    end: Option<AnyElement>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    palette: &Palette,
) -> AnyElement {
    let muted = palette.text_muted;
    let player = |name: &str, elo: Option<u32>| {
        h_flex()
            .flex_1()
            .min_w_0()
            .gap(space::S_NUDGE)
            .items_baseline()
            .child(div().truncate().child(name.to_string()))
            .children(elo.map(|elo| {
                div()
                    .flex_none()
                    .text_size(font::SMALL)
                    .text_color(muted)
                    .child(elo.to_string())
            }))
    };
    h_flex()
        .id(id)
        .test_support()
        .role(Role::Button)
        .keyboard_focus(palette.primary)
        .aria_label(label(game))
        .px(space::M)
        .py(space::S)
        .gap(space::M)
        .rounded(radii::BOX)
        .text_size(font::BODY)
        .cursor_pointer()
        .pressable(palette)
        .on_click(on_click)
        .child(player(&game.white, game.white_elo))
        .child(player(&game.black, game.black_elo))
        .child(
            column(64.)
                .font_weight(FontWeight::MEDIUM)
                .child(game.result.as_str()),
        )
        .when(!narrow, |row| {
            row.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(muted)
                    .child(game.event.clone().unwrap_or_default()),
            )
            .child(
                column(84.)
                    .text_color(muted)
                    .child(game.date.clone().unwrap_or_default()),
            )
            .child(
                column(44.)
                    .text_color(muted)
                    .child(game.eco.clone().unwrap_or_default()),
            )
            .child(
                column(52.)
                    .text_align_end()
                    .text_color(muted)
                    .child(game.plies.div_ceil(2).to_string()),
            )
        })
        .child(
            h_flex()
                .w(px(END_SLOT_WIDTH))
                .flex_none()
                .justify_center()
                .children(end),
        )
        .into_any_element()
}

pub fn label(game: &GameDbRow) -> String {
    text::data::against(&game.white, &game.black, &game.result)
}
