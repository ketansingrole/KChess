use super::search::typed;
use super::{
    DatabasePage, MASTERS_LABEL, RESULTS, TCEC_LABEL, install_masters, install_tcec, lichess,
    manage, player, tidy,
};
use crate::game_db;
use crate::game_db::Chosen;
use crate::theme::Palette;
use crate::widgets::{self, Choice, Pill};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::component::{Selectable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::types::{DatabaseInfo, DatabaseSource, GameDbResult};
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::direction::h_flex;
use kchess_ui::icon;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;
use kchess_ui_data::game_db_list;

impl DatabasePage {
    fn render_toolbar(&self, cx: &mut Context<Self>, palette: &Palette) -> impl IntoElement {
        use kchess_ui::text::database::{
            ANNOTATOR, CLEAR_FILTERS, COMMENT_TEXT, EVENT, FROM_YEAR, MANOEUVRE, MATERIAL,
            MAX_MOVES, MIN_MOVES, MORE_FILTERS, ORDER, PAWN_STRUCTURE, PIECES, PLAYER,
            PLAYERS_SIDE, RATING, THEME, TIME_CONTROL, TO_YEAR,
        };
        let player = typed(self.player_input.read(cx).value().as_ref()).is_some();
        let chosen = match self.result {
            None => 0,
            Some(GameDbResult::White) => 1,
            Some(GameDbResult::Draw) => 2,
            Some(GameDbResult::Black) => 3,
        };
        let results = widgets::pills(
            "database-result",
            RESULTS
                .iter()
                .map(|label| Pill {
                    icon: None,
                    label: label.text(),
                    badge: None,
                    disabled: false,
                })
                .collect(),
            chosen,
            {
                let page = cx.entity().downgrade();
                move |index, _, cx| {
                    page.update(cx, |this, cx| this.choose_result(index, cx))
                        .ok();
                }
            },
            true,
            palette,
        );
        let field = |input: &Entity<InputState>, width: f32, label: text::Message| {
            div()
                .w(px(width))
                .child(Input::new(input).cleanable(true).aria_label(label))
        };
        let select =
            |state: &Entity<SelectState<Vec<Choice>>>, width: f32, label: text::Message| {
                div()
                    .w(px(width))
                    .child(Select::new(state).accessibility_label(label))
            };
        let more = self.more || self.more_filtered(cx);
        let toolbar = h_flex()
            .flex_wrap()
            .gap(space::S)
            .child(
                div()
                    .w(px(180.))
                    .child(widgets::search_input(&self.player_input, PLAYER)),
            )
            .when(player, |row| {
                row.child(select(&self.side_select, 130., PLAYERS_SIDE))
            })
            .child(field(&self.event_input, 160., EVENT))
            .child(field(&self.from_input, 96., FROM_YEAR))
            .child(field(&self.to_input, 96., TO_YEAR))
            .child(select(&self.rating_select, 140., RATING))
            .child(results)
            .child(select(&self.sort_select, 160., ORDER))
            .child(
                Button::new("database-more")
                    .ghost()
                    .icon(icon("sliders-horizontal"))
                    .label(MORE_FILTERS)
                    .selected(more)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.more = !this.more;
                        cx.notify();
                    })),
            )
            .when(self.filtered(cx), |row| {
                row.child(
                    Button::new("database-clear")
                        .ghost()
                        .icon(icon("x"))
                        .label(CLEAR_FILTERS)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.clear_filters(window, cx)),
                        ),
                )
            });
        v_flex().gap(space::S).child(toolbar).when(more, |column| {
            column.child(
                h_flex()
                    .id("database-more-filters")
                    .flex_wrap()
                    .gap(space::S)
                    .child(field(&self.min_moves_input, 96., MIN_MOVES))
                    .child(field(&self.max_moves_input, 96., MAX_MOVES))
                    .child(select(&self.speed_select, 150., TIME_CONTROL))
                    .child(field(&self.material_input, 180., MATERIAL))
                    .child(select(&self.structure_select, 170., PAWN_STRUCTURE))
                    .child(field(&self.pieces_input, 180., PIECES))
                    .child(select(&self.theme_select, 220., THEME))
                    .child(field(&self.manoeuvre_input, 220., MANOEUVRE))
                    .child(field(&self.annotator_input, 160., ANNOTATOR))
                    .child(field(&self.comment_input, 200., COMMENT_TEXT)),
            )
        })
    }

    pub(super) fn render_row(
        &self,
        index: usize,
        narrow: bool,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let Some(game) = self.games.get(index) else {
            return div().into_any_element();
        };
        let chosen = game.clone();
        let label = game_db_list::label(game);
        let menu = self.games_menu(Chosen::Game(game.id), 1, Some(game.clone()), cx);
        let context = menu.clone();
        let actions = Button::new(("database-game-actions", index))
            .ghost()
            .small()
            .size(kchess_ui::widgets::ICON_TARGET)
            .icon(icon("ellipsis"))
            .accessibility_label(text::database::actions_for(&label))
            .tooltip(text::database::ACTIONS)
            .dropdown_menu_with_anchor(Anchor::TopRight, move |popup, _, _| menu.build(popup));
        div()
            .id(("database-game-menu", index))
            .child(game_db_list::row(
                ("database-game", index),
                game,
                narrow,
                Some(actions.into_any_element()),
                cx.listener(move |this, _, window, cx| this.open_game(&chosen, window, cx)),
                palette,
            ))
            .context_menu(move |popup, _, _| context.build(popup))
            .into_any_element()
    }

    pub(super) fn listed_rows(&self) -> usize {
        let first_page = self.loading.busy() && self.games.is_empty();
        if first_page || self.loading.error().is_some() {
            0
        } else {
            self.games.len()
        }
    }

    pub(super) fn render_chosen(&self, busy: bool, cx: &Context<Self>, palette: &Palette) -> Div {
        h_flex()
            .gap(space::M)
            .flex_wrap()
            .child(
                div().w(px(240.)).child(
                    Select::new(&self.database_select)
                        .small()
                        .accessibility_label(text::PAGE_DATABASE_SHORT),
                ),
            )
            .children(self.shown_database(cx).map(|info| {
                widgets::caption(
                    format!(
                        "{} · {}",
                        text::games_count(text::Count::of(info.games as f64)),
                        widgets::format_bytes(info.bytes as f64)
                    ),
                    palette,
                )
            }))
            .child(div().flex_1())
            .children(
                self.shown_database(cx)
                    .and_then(|info| info.player.clone())
                    .filter(|_| !busy)
                    .map(|earlier| {
                        Button::new("database-update-player")
                            .ghost()
                            .small()
                            .icon(icon("refresh-cw"))
                            .label(text::database::UPDATE_GAMES)
                            .on_click(move |_, window, cx| {
                                player::open(Some(earlier.clone()), window, cx)
                            })
                    }),
            )
            .children(
                self.shown_database(cx)
                    .and_then(|info| info.lichess_rating)
                    .filter(|_| !busy)
                    .map(|rating| {
                        Button::new("database-update-lichess")
                            .ghost()
                            .small()
                            .icon(icon("plus"))
                            .label(text::database::ADD_A_MONTH)
                            .on_click(move |_, window, cx| lichess::open(Some(rating), window, cx))
                    }),
            )
            .children(
                self.shown_database(cx)
                    .filter(|info| !busy && info.source != DatabaseSource::Own)
                    .cloned()
                    .map(tidy_button),
            )
            .when(
                !busy && self.shown_database(cx).is_some_and(manage::renamable),
                |row| {
                    row.child(
                        Button::new("database-rename")
                            .ghost()
                            .small()
                            .icon(icon("pencil"))
                            .label(text::database::RENAME)
                            .on_click(cx.listener(|this, _, window, cx| this.rename(window, cx))),
                    )
                },
            )
            .when(!busy, |row| {
                row.child(
                    Button::new("database-delete")
                        .ghost()
                        .small()
                        .icon(icon("trash-2"))
                        .label(text::database::DELETE_DATABASE)
                        .on_click(cx.listener(|this, _, window, cx| this.delete(window, cx))),
                )
            })
    }

    pub(super) fn render_downloads(
        &self,
        busy: bool,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Div {
        let masters = self
            .databases(cx)
            .iter()
            .any(|info| info.source == DatabaseSource::Master);
        let engines = self
            .databases(cx)
            .iter()
            .any(|info| info.source == DatabaseSource::Tcec);
        h_flex()
            .gap(space::M)
            .flex_wrap()
            .child(game_db::import_card(cx, true, palette))
            .when(!busy, |row| {
                row.child(
                    Button::new("database-add")
                        .outline()
                        .small()
                        .icon(icon("download"))
                        .label(text::database::ADD_GAMES)
                        .dropdown_caret(true)
                        .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, _| {
                            menu.item(
                                PopupMenuItem::new(text::database::PLAYERS_GAMES)
                                    .icon(icon("user"))
                                    .on_click(|_, window, cx| player::open(None, window, cx)),
                            )
                            .item(
                                PopupMenuItem::new(text::database::LICHESS_GAMES)
                                    .icon(icon("download"))
                                    .on_click(|_, window, cx| lichess::open(None, window, cx)),
                            )
                            .separator()
                            .item(
                                PopupMenuItem::new(if masters {
                                    text::database::UPDATE_BROADCAST_GAMES.text()
                                } else {
                                    MASTERS_LABEL.text()
                                })
                                .icon(icon("download"))
                                .on_click(|_, window, cx| install_masters(window, cx)),
                            )
                            .item(
                                PopupMenuItem::new(if engines {
                                    text::database::UPDATE_ENGINE_GAMES.text()
                                } else {
                                    TCEC_LABEL.text()
                                })
                                .icon(icon("download"))
                                .on_click(|_, window, cx| install_tcec(window, cx)),
                            )
                        }),
                )
            })
            .child(div().flex_1())
            .child(
                Button::new("database-manage")
                    .ghost()
                    .small()
                    .icon(icon("hard-drive"))
                    .label(text::database::MANAGE)
                    .tooltip(text::database::EVERY_DATABASE_ITS_SIZE_AND_THE)
                    .on_click(|_, window, cx| manage::open(window, cx)),
            )
    }

    pub(super) fn render_games_top(
        &self,
        narrow: bool,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let first_page = self.loading.busy() && self.games.is_empty();
        let content = if first_page {
            div()
                .p(space::XXL)
                .child(widgets::loading_rows(
                    "database-games-loading",
                    text::database::LOADING_GAMES,
                    6,
                    palette,
                ))
                .into_any_element()
        } else if let Some(error) = self.loading.error() {
            div()
                .p(space::XXL)
                .child(widgets::retry_line(
                    "database-games-retry",
                    error.clone(),
                    palette.error,
                    cx.listener(|this, _, _, cx| this.reload(cx)),
                ))
                .into_any_element()
        } else if self.games.is_empty() {
            self.render_no_games(cx, palette)
        } else {
            game_db_list::head(narrow, palette).into_any_element()
        };
        let paged = self.paged();
        let position = self.render_position(cx, palette);
        let found = self.render_found(paged, cx);
        v_flex()
            .gap(space::M)
            .child(self.render_toolbar(cx, palette))
            .children(position)
            .child(
                widgets::card_part(widgets::CardPart::Top, palette)
                    .children(found)
                    .child(content),
            )
            .into_any_element()
    }

    fn render_no_games(&self, cx: &mut Context<Self>, palette: &Palette) -> AnyElement {
        let filtered = self.filtered(cx);
        let title = if filtered {
            text::database::NO_GAMES_MATCH_THESE_FILTERS
        } else {
            text::database::NO_GAMES_IN_THIS_DATABASE
        };
        widgets::empty_state(
            icon("search"),
            title,
            if filtered {
                text::database::CLEAR_THE_FILTERS_TO_SEE_EVERY
            } else {
                text::database::IMPORT_A_PGN_FILE_OR_DOWNLOAD
            },
            palette,
        )
        .when(filtered, |empty| {
            empty.child(
                Button::new("database-empty-clear")
                    .outline()
                    .label(text::database::CLEAR_FILTERS)
                    .on_click(cx.listener(|this, _, window, cx| this.clear_filters(window, cx))),
            )
        })
        .into_any_element()
    }

    fn paged(&self) -> bool {
        let first_page = self.loading.busy() && self.games.is_empty();
        !first_page && self.loading.error().is_none() && self.total > 0
    }

    pub(super) fn render_games_bottom(
        &self,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let pages = self.total.div_ceil(self.page_size).max(1);
        let pager = div().pt(space::M).child(
            widgets::pager(
                "database",
                self.page,
                pages,
                cx.listener(|this, page: &usize, _, cx| {
                    this.page = *page;
                    this.load(cx);
                }),
            )
            .range(self.page_size, self.total)
            .page_size(&self.size_select),
        );
        let attribution = self
            .shown_database(cx)
            .and_then(|info| info.attribution.clone())
            .map(|text| {
                div()
                    .text_size(font::CAPTION)
                    .text_color(palette.text_muted)
                    .child(text)
            });
        v_flex()
            .gap(space::M)
            .child(
                widgets::card_part(widgets::CardPart::Bottom, palette)
                    .when(self.paged(), |card| card.child(pager)),
            )
            .children(attribution)
            .into_any_element()
    }

    fn render_position(
        &self,
        cx: &Context<Self>,
        palette: &Palette,
    ) -> Option<impl IntoElement + use<>> {
        self.position.clone().map(|fen| {
            h_flex()
                .gap(space::S)
                .text_size(font::SMALL)
                .text_color(palette.text_muted)
                .child(icon("crosshair").size(icon_size::SMALL))
                .child(
                    div()
                        .truncate()
                        .child(text::database::games_with_the_position(&fen)),
                )
                .child(
                    Button::new("database-position-clear")
                        .ghost()
                        .small()
                        .size(kchess_ui::widgets::ICON_TARGET)
                        .icon(icon("x"))
                        .accessibility_label(text::database::ANY_POSITION)
                        .tooltip(text::database::ANY_POSITION)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.position = None;
                            this.reload(cx);
                        })),
                )
        })
    }

    fn render_found(
        &self,
        paged: bool,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        self.found(cx).filter(|_| paged).map(|chosen| {
            let count = self.total as u64;
            let menu = self.games_menu(chosen, count, None, cx);
            h_flex().justify_row_end().pb(space::XS).child(
                Button::new("database-found")
                    .ghost()
                    .small()
                    .icon(icon("ellipsis"))
                    .label(text::database::all(text::games_count(text::Count::of(
                        count as f64,
                    ))))
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |popup, _, _| {
                        menu.build(popup)
                    }),
            )
        })
    }
}

fn tidy_button(info: DatabaseInfo) -> impl IntoElement {
    let (copies, names) = (info.clone(), info);
    Button::new("database-tidy")
        .ghost()
        .small()
        .icon(icon("eraser"))
        .label(text::database::TIDY_UP)
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
            let (copies, names) = (copies.clone(), names.clone());
            menu.item(
                PopupMenuItem::new(text::database::REMOVE_DUPLICATE_GAMES)
                    .icon(icon("copy"))
                    .on_click(move |_, window, cx| {
                        tidy::remove_duplicates(copies.clone(), window, cx)
                    }),
            )
            .item(
                PopupMenuItem::new(text::database::MERGE_PLAYER_NAMES)
                    .icon(icon("users"))
                    .on_click(move |_, window, cx| tidy::merge_names(names.clone(), window, cx)),
            )
        })
}
