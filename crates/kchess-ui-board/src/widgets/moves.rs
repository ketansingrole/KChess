use super::*;
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use kchess_domain::variant::Setup;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FirstMove {
    pub number: usize,
    pub black: bool,
}

impl Default for FirstMove {
    fn default() -> Self {
        Self {
            number: 1,
            black: false,
        }
    }
}

fn move_at(index: usize, first: FirstMove) -> FirstMove {
    let ply = index + usize::from(first.black);
    FirstMove {
        number: first.number + ply / 2,
        black: ply % 2 == 1,
    }
}

pub struct MoveSheet<'a> {
    pub sans: &'a [String],
    pub shown: usize,
    pub first: FirstMove,
}

pub(crate) const SHEET_NUMBER_WIDTH: Pixels = px(36.);

pub fn sheet_text<E: Styled>(sheet: E) -> E {
    sheet
        .text_size(font::BODY)
        .line_height(px(20.))
        .font_features(tabular())
}

pub fn sheet_number(
    id: impl Into<ElementId>,
    number: usize,
    palette: &Palette,
) -> gpui_kit::base::ObservedElement<Stateful<Div>> {
    div()
        .id(id)
        .test_support()
        .w(SHEET_NUMBER_WIDTH)
        .flex_none()
        .pad_end(space::S)
        .text_align_end()
        .text_color(palette.dimmed)
        .child(number.to_string())
}

pub fn sheet_gap(palette: &Palette) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .px(space::S)
        .text_color(palette.text_muted)
        .child("…")
}

pub fn move_button(
    id: impl Into<ElementId>,
    label: SharedString,
    active: bool,
    palette: &Palette,
) -> gpui_kit::base::ObservedElement<Stateful<Div>> {
    h_flex()
        .id(id)
        .test_support()
        .role(Role::Button)
        .keyboard_focus(palette.primary)
        .aria_label(label)
        .aria_selected(active)
        .rounded(radii::SMALL)
        .cursor_pointer()
        .when(active, |cell| {
            cell.bg(tint(palette.primary, kchess_ui::theme::Tint::Soft))
                .font_weight(FontWeight::MEDIUM)
        })
        .when(!active, |cell| cell.pressable(palette))
}

pub fn sheet_move(
    id: impl Into<ElementId>,
    label: SharedString,
    active: bool,
    palette: &Palette,
) -> gpui_kit::base::ObservedElement<Stateful<Div>> {
    move_button(id, label, active, palette)
        .flex_1()
        .min_w_0()
        .px(space::S)
        .py(space::XXS)
}

pub const SHEET_ROW: Pixels = px(26.);

pub fn sheet_row(cells: Vec<AnyElement>, index: usize, palette: &Palette) -> Div {
    let white_alone = cells.len() == 2;
    h_flex()
        .h(SHEET_ROW)
        .gap(space::XXS)
        .rounded(radii::SMALL)
        .when(index % 2 == 1, |row| {
            row.bg(kchess_ui::theme::tint(
                palette.accented,
                kchess_ui::theme::Tint::Strong,
            ))
        })
        .children(cells)
        .when(white_alone, |row| row.child(div().flex_1().px(space::S)))
}

pub fn reveal(scroll: ScrollHandle, due: impl FnOnce() -> bool + 'static) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            if !due() {
                return;
            }
            let view = scroll.bounds();
            let mut offset = scroll.offset();
            let margin = px(8.);
            if bounds.bottom() + margin > view.bottom() {
                offset.y -= bounds.bottom() + margin - view.bottom();
            } else if bounds.top() - margin < view.top() {
                offset.y += view.top() - (bounds.top() - margin);
            } else {
                return;
            }
            scroll.set_offset(offset);
            // gpui-lints: allow(unreduced_motion) one frame for a scroll made at once, no motion
            window.request_animation_frame();
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full()
}

pub fn moves_list(
    id: impl Into<ElementId>,
    sheet: MoveSheet<'_>,
    empty: SharedString,
    select: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
    figurine: crate::notation::Figurine,
    palette: &Palette,
) -> MovesList {
    MovesList {
        id: id.into(),
        sans: sheet.sans.to_vec(),
        shown: sheet.shown,
        first: sheet.first,
        empty,
        select: std::rc::Rc::new(select),
        figurine,
        palette: *palette,
        game: None,
    }
}

struct Game {
    setup: Setup,
    moves: Vec<String>,
    orientation: shakmaty::Color,
}

impl Game {
    fn fen(&self, ply: usize) -> Option<String> {
        crate::game::view::position_at(&self.setup, &self.moves, ply)
            .map(|position| kchess_domain::rules::make_fen(&position))
    }

    fn menu(self: &std::rc::Rc<Self>, ply: usize, menu: PopupMenu) -> PopupMenu {
        let (copied, analysed) = (self.clone(), self.clone());
        menu.item(
            PopupMenuItem::new(text::board::COPY_FEN)
                .icon(kchess_ui::icon("copy"))
                .on_click(move |_, window, cx| {
                    crate::export::copy(copied.fen(ply), "FEN", window, cx)
                }),
        )
        .item(
            PopupMenuItem::new(text::board::ANALYSE_FROM_HERE)
                .icon(kchess_ui::icon("microscope"))
                .on_click(move |_, window, cx| {
                    let Some(fen) = analysed.fen(ply) else {
                        return;
                    };
                    let open = crate::analysis::Open::Setup {
                        setup: Setup {
                            variant: analysed.setup.variant,
                            fen,
                        },
                        orientation: analysed.orientation,
                    };
                    window.defer(cx, move |window, cx| {
                        crate::analysis::open(open, window, cx)
                    });
                }),
        )
    }
}

impl MovesList {
    pub fn game(mut self, setup: &Setup, moves: &[String], orientation: shakmaty::Color) -> Self {
        self.game = Some(std::rc::Rc::new(Game {
            setup: setup.clone(),
            moves: moves.to_vec(),
            orientation,
        }));
        self
    }
}

#[derive(Default)]
struct Follow {
    scroll: ScrollHandle,
    revealed: std::rc::Rc<std::cell::Cell<Option<usize>>>,
}

type SelectPly = std::rc::Rc<dyn Fn(usize, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct MovesList {
    id: ElementId,
    sans: Vec<String>,
    shown: usize,
    first: FirstMove,
    empty: SharedString,
    select: SelectPly,
    figurine: crate::notation::Figurine,
    palette: Palette,
    game: Option<std::rc::Rc<Game>>,
}

impl RenderOnce for MovesList {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let MovesList {
            id,
            sans,
            shown: ply,
            first,
            empty,
            select,
            figurine,
            palette,
            game,
        } = self;
        let palette = &palette;
        let follow = window.use_keyed_state(
            ElementId::NamedChild(std::sync::Arc::new(id.clone()), "follow".into()),
            cx,
            |_, _| Follow::default(),
        );
        let (scroll, revealed) = {
            let follow = follow.read(cx);
            (follow.scroll.clone(), follow.revealed.clone())
        };
        let mut rows = Vec::new();
        let mut row: Vec<AnyElement> = Vec::new();
        let kept_in_view = ply.max(1);
        for (index, san) in sans.iter().enumerate() {
            let at = move_at(index, first);
            if !at.black || index == 0 {
                if !row.is_empty() {
                    rows.push(std::mem::take(&mut row));
                }
                row.push(
                    sheet_number(("move-number", index), at.number, palette).into_any_element(),
                );
                if at.black {
                    row.push(sheet_gap(palette).into_any_element());
                }
            }
            let active = ply == index + 1;
            let revealing = kept_in_view == index + 1;
            let select = select.clone();
            let cell = sheet_move(("move", index), san.clone().into(), active, palette)
                .on_click(move |_, window, cx| select(index + 1, window, cx))
                .child(crate::notation::shown(san, &figurine))
                .when(revealing, |cell| {
                    let (scroll, revealed) = (scroll.clone(), revealed.clone());
                    cell.relative().child(reveal(scroll, move || {
                        revealed.replace(Some(ply)) != Some(ply)
                    }))
                });
            row.push(match game.clone() {
                Some(game) => cell
                    .context_menu(move |menu, _, _| game.menu(index + 1, menu))
                    .into_any_element(),
                None => cell.into_any_element(),
            });
        }
        if !row.is_empty() {
            rows.push(row);
        }
        sheet_text(
            div()
                .id(id)
                .test_support()
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&scroll)
                .on_scroll(move |_, _, cx| {
                    if scroll.max_offset().y > px(0.) {
                        cx.stop_propagation();
                    }
                }),
        )
        .when(sans.is_empty(), |list| {
            list.child(
                div()
                    .id("moves-empty")
                    .test_support()
                    .aria_label(empty.clone())
                    .text_color(palette.text_muted)
                    .child(empty),
            )
        })
        .children(
            rows.into_iter()
                .enumerate()
                .map(|(index, cells)| sheet_row(cells, index, palette)),
        )
    }
}

pub enum TurnButton {
    Flip(ClickHandler),
    Named(SharedString, ClickHandler),
}

pub fn move_controls(
    ply: usize,
    count: usize,
    select: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
    turn: TurnButton,
) -> impl IntoElement {
    let (label, keyed, click): (SharedString, bool, _) = match turn {
        TurnButton::Flip(click) => (text::FLIP_BOARD.into(), true, click),
        TurnButton::Named(label, click) => (label, false, click),
    };
    let targets = [
        ("skip-back", text::board::GO_TO_START, 0, ply == 0),
        (
            "chevron-left",
            text::board::PREVIOUS_MOVE,
            ply.saturating_sub(1),
            ply == 0,
        ),
        (
            "chevron-right",
            text::board::NEXT_MOVE,
            (ply + 1).min(count),
            ply == count,
        ),
        (
            "skip-forward",
            text::board::GO_TO_LAST_MOVE,
            count,
            ply == count,
        ),
    ];
    let icons = [
        icon("skip-back"),
        icon("chevron-left"),
        icon("chevron-right"),
        icon("skip-forward"),
    ];
    h_flex()
        .justify_center()
        .gap(space::XS)
        .children(
            targets
                .into_iter()
                .zip(icons)
                .map(|((id, label, target, disabled), glyph)| {
                    let select = select.clone();
                    Button::new(id)
                        .ghost()
                        .small()
                        .size(kchess_ui::widgets::ICON_TARGET)
                        .icon(glyph)
                        .tooltip(label)
                        .accessibility_label(label)
                        .disabled(disabled)
                        .on_click(move |_, window, cx| select(target, window, cx))
                }),
        )
        .child(
            Button::new("flip")
                .ghost()
                .small()
                .size(kchess_ui::widgets::ICON_TARGET)
                .icon(icon("arrow-up-down"))
                .map(|button| {
                    if keyed {
                        button.tooltip_with_action(label.clone(), &crate::FlipBoard, None)
                    } else {
                        button.tooltip(label.clone())
                    }
                })
                .accessibility_label(label)
                .on_click(click),
        )
}

const MOVE_ENTRY_WIDTH: Pixels = px(240.);

pub fn move_entry(input: &Entity<InputState>, enabled: bool, palette: &Palette) -> Div {
    text_entry(
        input,
        enabled,
        text::board::ENTER_A_CHESS_MOVE_IN_SAN.as_str(),
        true,
        palette,
    )
}

pub fn text_entry(
    input: &Entity<InputState>,
    enabled: bool,
    label: &'static str,
    submit: bool,
    palette: &Palette,
) -> Div {
    h_flex()
        .w(MOVE_ENTRY_WIDTH)
        .min_w_0()
        .h(PLAYER_LINE)
        .border_1()
        .border_color(palette.border_accented)
        .rounded(radii::BOX)
        .bg(palette.bg)
        .when(!enabled, |entry| {
            entry.opacity(kchess_ui::theme::fade::DISABLED)
        })
        .child(
            div().flex_1().min_w_0().text_size(font::BODY).child(
                Input::new(input)
                    .appearance(false)
                    .small()
                    .disabled(!enabled)
                    .aria_label(label),
            ),
        )
        .when(submit, |entry| {
            entry.child(
                div()
                    .w(px(32.))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_start_1()
                    .border_color(palette.border)
                    .text_color(palette.text_muted)
                    .child("↵"),
            )
        })
}

const NARROW_PANEL: Pixels = px(400.);

const PANEL_PADDING_AND_BORDER: Pixels = px(34.);

pub fn is_narrow(width: Pixels) -> bool {
    width > px(0.) && width - PANEL_PADDING_AND_BORDER <= NARROW_PANEL
}

pub struct Action(AnyElement, bool);

impl From<AnyElement> for Action {
    fn from(element: AnyElement) -> Action {
        Action(element, true)
    }
}

pub fn fit(element: impl IntoElement) -> Action {
    Action(element.into_any_element(), false)
}

pub fn panel_actions(narrow: bool, actions: impl IntoIterator<Item = Action>) -> Div {
    h_flex()
        .w_full()
        .gap(space::S)
        .when(narrow, |row| row.flex_wrap())
        .children(actions.into_iter().map(|Action(element, fill)| {
            h_flex()
                .min_w_0()
                .justify_center()
                .when(fill, |cell| cell.flex_1())
                .when(!fill, |cell| cell.flex_none())
                .when(narrow && fill, |cell| cell.min_w(relative(0.45)))
                .child(element)
        }))
}

pub fn input_row(entry: Div, controls: impl IntoElement) -> Div {
    entry_line(entry, Some(controls.into_any_element()))
}

pub fn lone_entry(entry: Div) -> Div {
    entry_line(entry, None)
}

fn entry_line(entry: Div, controls: Option<AnyElement>) -> Div {
    h_flex().w_full().min_w_0().justify_row_end().child(
        h_flex()
            .flex_1()
            .min_w_0()
            .gap(space::S)
            .justify_row_end()
            .child(entry)
            .children(controls.map(|controls| {
                div()
                    .flex_none()
                    .max_w(relative(0.6))
                    .min_w_0()
                    .child(controls)
            })),
    )
}

pub fn move_row(entry: Div, controls: impl IntoElement) -> AnyElement {
    h_flex()
        .flex_1()
        .min_w_0()
        .child(input_row(entry, controls))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{FirstMove, move_at};

    #[test]
    fn moves_are_numbered_from_the_game_s_first_move() {
        let setup = kchess_domain::variant::Setup::standard_at(
            "r1bqkbnr/pppp1ppp/2n5/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R b KQkq - 3 30",
        );
        let first = crate::game::view::first_move(&setup);
        assert_eq!(
            first,
            FirstMove {
                number: 30,
                black: true
            }
        );
        let numbered: Vec<_> = (0..3).map(|index| move_at(index, first)).collect();
        assert_eq!(
            numbered,
            [
                FirstMove {
                    number: 30,
                    black: true
                },
                FirstMove {
                    number: 31,
                    black: false
                },
                FirstMove {
                    number: 31,
                    black: true
                },
            ]
        );
        let usual = kchess_domain::variant::Setup::standard();
        assert_eq!(crate::game::view::first_move(&usual), FirstMove::default());
        assert_eq!(
            move_at(2, FirstMove::default()),
            FirstMove {
                number: 2,
                black: false
            }
        );
    }
}
