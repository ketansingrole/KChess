use super::*;
use gpui_kit::component::color_picker::{ColorPickerEvent, ColorPickerState, ColorSelect};
use gpui_kit::component::popover::Popover;
use kchess_contracts::types::{FrontendPreferences, OwnPicture, OwnPictureOf, PiecesBy};
use kchess_domain::looks::{OWN_COLOURS, OWN_PICTURE, Whose, is_picture};
use kchess_ui::theme::font;

use crate::widgets::KeyboardFocus as _;

const PIECES_BY: [(PiecesBy, text::Message); 2] = [
    (PiecesBy::Color, text::settings::WHITE_AND_BLACK),
    (PiecesBy::Side, text::settings::YOU_AND_YOUR_OPPONENT),
];

const ROLES: [Role; 6] = [
    Role::Pawn,
    Role::Knight,
    Role::Bishop,
    Role::Rook,
    Role::Queen,
    Role::King,
];

const LARGEST_CELL: Pixels = px(72.);
const ROW_NAME: Pixels = px(96.);
const ROW_NAME_BESIDE_FROM: Pixels = px(520.);
const CHOICE: Pixels = px(52.);
const CHOICES_ACROSS: usize = 5;
const COLOUR_FIELD: Pixels = px(150.);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PictureFor {
    Board,
    Piece(Whose, Role),
}

#[derive(Clone)]
pub(super) struct OwnColours {
    pub(super) light: Entity<ColorPickerState>,
    pub(super) dark: Entity<ColorPickerState>,
}

impl OwnColours {
    pub(super) fn new(window: &mut Window, cx: &mut Context<SettingsPage>) -> OwnColours {
        let frontend = crate::settings::frontend(cx).clone();
        let mut picker = |hex: &str| {
            let colour = kchess_ui::theme::hex(hex);
            cx.new(|cx| ColorPickerState::new(window, cx).default_value(colour))
        };
        OwnColours {
            light: picker(&frontend.own_board_light),
            dark: picker(&frontend.own_board_dark),
        }
    }

    pub(super) fn follow(&self, cx: &mut Context<SettingsPage>) -> [Subscription; 2] {
        [
            cx.subscribe(&self.light, |_, _, event: &ColorPickerEvent, cx| {
                if let Some(colour) = picked(event) {
                    crate::settings::change(cx, |s| s.frontend.own_board_light = colour);
                }
            }),
            cx.subscribe(&self.dark, |_, _, event: &ColorPickerEvent, cx| {
                if let Some(colour) = picked(event) {
                    crate::settings::change(cx, |s| s.frontend.own_board_dark = colour);
                }
            }),
        ]
    }

    pub(super) fn show(
        &self,
        frontend: &FrontendPreferences,
        window: &mut Window,
        cx: &mut Context<SettingsPage>,
    ) {
        for (picker, hex) in [
            (&self.light, &frontend.own_board_light),
            (&self.dark, &frontend.own_board_dark),
        ] {
            picker.update(cx, |picker, cx| {
                if picker.value().map(opaque_hex).as_ref() != Some(hex) {
                    picker.set_value(kchess_ui::theme::hex(hex), window, cx);
                }
            });
        }
    }
}

fn picked(event: &ColorPickerEvent) -> Option<String> {
    let ColorPickerEvent::Change(colour) = event;
    colour.map(opaque_hex)
}

fn opaque_hex(colour: Hsla) -> String {
    let colour = colour.to_rgb();
    let [red, green, blue] =
        [colour.r, colour.g, colour.b].map(|channel| (channel * 255.).round() as u8);
    format!("#{red:02x}{green:02x}{blue:02x}")
}

fn preset_colours(pick: impl Fn(u32, u32) -> u32) -> Vec<Hsla> {
    looks::boards()
        .iter()
        .filter_map(|board| match board.surface {
            looks::Surface::Colors { light, dark } => {
                Some(kchess_ui::theme::data_color(pick(light, dark)))
            }
            _ => None,
        })
        .collect()
}

fn role_name(role: Role) -> text::Message {
    text::piece_named(kchess_domain::material::name(role))
}

fn row_name(whose: Whose) -> text::Message {
    match whose {
        Whose::White => text::side_title(Color::White),
        Whose::Black => text::side_title(Color::Black),
        Whose::Yours => text::settings::YOU,
        Whose::Opponents => text::settings::OPPONENT,
    }
}

fn square_under(whose: Whose) -> Hsla {
    if whose.shown_as().is_white() {
        kchess_ui::theme::chess::light_square()
    } else {
        kchess_ui::theme::chess::dark_square()
    }
}

fn piece_id(whose: Whose, role: Role) -> String {
    format!("{whose:?}-{role:?}").to_lowercase()
}

impl SettingsPage {
    pub(super) fn choose_own_picture(
        &mut self,
        of: PictureFor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = text::settings::CHOOSE_A_PICTURE;
        let chosen = kchess_ui_app::file_prompt::choose_file(title, window, cx);
        self.own_picture = Some(cx.spawn_in(window, async move |this, cx| {
            let Some(path) = chosen.await else {
                return;
            };
            let kind = match of {
                PictureFor::Board => OwnPictureOf::Board,
                PictureFor::Piece(..) => OwnPictureOf::Piece,
            };
            let Ok(added) = this.update(cx, |_, cx| {
                kchess_ui_board::own_pictures::add(&path, kind, cx)
            }) else {
                return;
            };
            let added = added.await;
            this.update_in(cx, |_, window, cx| match added {
                Ok(picture) => use_picture(of, picture, cx),
                Err(cause) => kchess_ui_app::notifications::error(
                    None,
                    kchess_ui_app::loading::failure("pictures", &cause),
                    window,
                    cx,
                ),
            })
            .ok();
        }));
    }

    pub(super) fn own_board_options(
        &self,
        frontend: &FrontendPreferences,
        item: Pixels,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> [AnyElement; 2] {
        let own_colours = looks::own_colours(frontend);
        let colours = option(
            "board-own-colours",
            item,
            frontend.board_theme == OWN_COLOURS,
            appearance::board_swatch(&own_colours.surface, item),
            text::settings::MY_COLOURS,
            None,
            |cx| crate::settings::change(cx, |s| s.frontend.board_theme = OWN_COLOURS.into()),
            palette,
        );
        let picture = looks::own_picture(frontend);
        let held = picture.is_some();
        let page = cx.entity().downgrade();
        let swatch = match &picture {
            Some(board) => appearance::board_swatch(&board.surface, item).into_any_element(),
            None => div()
                .size(appearance::picture_width(item))
                .rounded(radii::SMALL)
                .bg(palette.accented)
                .flex()
                .items_center()
                .justify_center()
                .child(icon("image").size(kchess_ui::theme::icon_size::XL))
                .into_any_element(),
        };
        let picture = option_in_window(
            "board-own-picture",
            item,
            held && frontend.board_theme == OWN_PICTURE,
            swatch,
            text::settings::MY_PICTURE,
            None,
            move |window, cx| {
                if held {
                    crate::settings::change(cx, |s| s.frontend.board_theme = OWN_PICTURE.into());
                } else {
                    page.update(cx, |page, cx| {
                        page.choose_own_picture(PictureFor::Board, window, cx)
                    })
                    .ok();
                }
            },
            palette,
        );
        [colours.into_any_element(), picture.into_any_element()]
    }

    pub(super) fn own_board_controls(
        &self,
        frontend: &FrontendPreferences,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        match frontend.board_theme.as_str() {
            OWN_COLOURS => Some(self.colour_fields(palette).into_any_element()),
            OWN_PICTURE if looks::own_picture(frontend).is_some() => Some(
                h_flex()
                    .flex_wrap()
                    .gap(space::L)
                    .child(
                        Button::new("own-board-picture")
                            .outline()
                            .icon(icon("image"))
                            .label(text::settings::CHOOSE_A_PICTURE)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.choose_own_picture(PictureFor::Board, window, cx)
                            })),
                    )
                    .child(
                        Switch::new("own-board-squares")
                            .checked(frontend.own_board_squares)
                            .label(text::settings::DRAW_SQUARES_OVER_IT.as_str())
                            .on_click(|&on, _, cx| {
                                crate::settings::change(cx, move |s| {
                                    s.frontend.own_board_squares = on;
                                });
                            }),
                    )
                    .into_any_element(),
            ),
            _ => None,
        }
    }

    fn colour_fields(&self, palette: &Palette) -> impl IntoElement {
        let field = |name: text::Message, picker: &Entity<ColorPickerState>, presets| {
            h_flex()
                .gap(space::S)
                .text_size(font::SMALL)
                .text_color(palette.text)
                .child(name)
                .child(
                    div().w(COLOUR_FIELD).child(
                        ColorSelect::new(picker)
                            .accessibility_label(name)
                            .featured_colors(presets),
                    ),
                )
        };
        h_flex()
            .flex_wrap()
            .gap(space::L)
            .child(field(
                text::settings::LIGHT_SQUARES,
                &self.own_colours.light,
                preset_colours(|light, _| light),
            ))
            .child(field(
                text::settings::DARK_SQUARES,
                &self.own_colours.dark,
                preset_colours(|_, dark| dark),
            ))
    }

    pub(super) fn each_piece(
        &self,
        frontend: &FrontendPreferences,
        width: Pixels,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> Div {
        let beside = width >= ROW_NAME_BESIDE_FROM;
        let names = if beside { ROW_NAME } else { px(0.) };
        let across = (width - names - OPTION_GAP * ROLES.len() as f32) / ROLES.len() as f32;
        let cell = across.min(LARGEST_CELL);
        let rows = Whose::rows(frontend.pieces_by).map(|whose| {
            let cells = h_flex().gap(OPTION_GAP).children(
                ROLES
                    .into_iter()
                    .map(|role| self.piece_cell(frontend, (whose, role), cell, palette, cx)),
            );
            let name = div()
                .text_size(font::SMALL)
                .text_color(palette.text_muted)
                .child(row_name(whose));
            if beside {
                h_flex()
                    .gap(OPTION_GAP)
                    .child(name.w(names).flex_none())
                    .child(cells)
            } else {
                v_flex().gap(space::XS).child(name).child(cells)
            }
        });
        v_flex()
            .gap(space::M)
            .child(h_flex().child(choice(
                "pieces-by",
                &items(&PIECES_BY),
                frontend.pieces_by,
                |s, by| s.frontend.pieces_by = by,
                palette,
            )))
            .children(rows)
    }

    fn piece_cell(
        &self,
        frontend: &FrontendPreferences,
        (whose, role): (Whose, Role),
        cell: Pixels,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let shown = Piece {
            color: whose.shown_as(),
            role,
        };
        let chosen = frontend.own_pieces.chosen(whose, role);
        let art = chosen
            .and_then(|choice| looks::choice_path(choice, shown))
            .unwrap_or_else(|| looks::piece_path(&frontend.piece_set, shown).into());
        let name = SharedString::from(format!("{} · {}", row_name(whose), role_name(role)));
        let trigger = Button::new(SharedString::from(format!(
            "own-piece-{}",
            piece_id(whose, role)
        )))
        .ghost()
        .size(cell)
        .p_0()
        .bg(square_under(whose))
        .when(chosen.is_some(), |button| {
            button.border_2().border_color(palette.primary)
        })
        .accessibility_label(name.clone())
        .tooltip(name.clone())
        .child(img(art).size(cell * 0.88));
        let page = cx.entity().downgrade();
        Popover::new(SharedString::from(format!(
            "own-piece-choices-{}",
            piece_id(whose, role)
        )))
        .trigger(trigger)
        .content(move |_, _, cx| piece_choices(&page, (whose, role), name.clone(), cx))
    }
}

fn use_picture(of: PictureFor, picture: OwnPicture, cx: &mut App) {
    crate::settings::change(cx, move |s| match of {
        PictureFor::Board => {
            s.frontend.own_board_squares = !picture.squares.is_some_and(|squares| squares.drawn);
            s.frontend.own_board_picture = picture.id;
            s.frontend.board_theme = OWN_PICTURE.into();
        }
        PictureFor::Piece(whose, role) => {
            s.frontend.own_pieces.choose(whose, role, Some(picture.id));
        }
    });
}

fn choose_piece(whose: Whose, role: Role, choice: Option<String>, cx: &mut App) {
    crate::settings::change(cx, move |s| {
        s.frontend.own_pieces.choose(whose, role, choice);
    });
}

fn piece_choices(
    page: &WeakEntity<SettingsPage>,
    (whose, role): (Whose, Role),
    name: SharedString,
    cx: &App,
) -> Div {
    let palette = *cx.global::<Palette>();
    let frontend = crate::settings::frontend(cx);
    let chosen = frontend.own_pieces.chosen(whose, role);
    let shown = Piece {
        color: whose.shown_as(),
        role,
    };
    let tile = |id: &str, name: SharedString, art: SharedString| {
        let choice = id.to_owned();
        let current = chosen == Some(id);
        div()
            .id(SharedString::from(format!("own-choice-{id}")))
            .test_support()
            .role(gpui_kit::Role::Button)
            .aria_label(name)
            .aria_selected(current)
            .size(CHOICE)
            .p(space::XS)
            .rounded(radii::BOX)
            .border_2()
            .border_color(if current {
                palette.primary
            } else {
                gpui_kit::transparent_black()
            })
            .bg(square_under(whose))
            .cursor_pointer()
            .keyboard_focus(palette.primary)
            .on_click(move |_, _, cx| choose_piece(whose, role, Some(choice.clone()), cx))
            .child(img(art).size_full())
            .into_any_element()
    };
    let own = chosen
        .filter(|choice| is_picture(choice))
        .and_then(|choice| {
            let art = looks::choice_path(choice, shown)?;
            Some(tile(choice, text::settings::MY_PICTURE.into(), art))
        });
    let sets = looks::piece_sets().iter().map(|set| {
        tile(
            &set.id,
            set.name.clone().into(),
            looks::piece_path(&set.id, shown).into(),
        )
    });
    let tiles: Vec<AnyElement> = sets.chain(own).collect();
    let page = page.clone();
    v_flex()
        .gap(space::M)
        .p(space::XS)
        .child(
            div()
                .text_size(font::SMALL)
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.highlighted)
                .child(name),
        )
        .child(grid(CHOICES_ACROSS, tiles))
        .child(
            h_flex()
                .gap(space::S)
                .child(
                    Button::new("own-piece-picture")
                        .outline()
                        .small()
                        .icon(icon("image"))
                        .label(text::settings::CHOOSE_A_PICTURE)
                        .on_click(move |_, window, cx| {
                            page.update(cx, |page, cx| {
                                page.choose_own_picture(PictureFor::Piece(whose, role), window, cx)
                            })
                            .ok();
                        }),
                )
                .when(chosen.is_some(), |actions| {
                    actions.child(
                        Button::new("own-piece-reset")
                            .ghost()
                            .small()
                            .label(text::settings::USE_THE_PIECE_SET)
                            .on_click(move |_, _, cx| choose_piece(whose, role, None, cx)),
                    )
                }),
        )
}
