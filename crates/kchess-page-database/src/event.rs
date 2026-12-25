use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::{WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::{DatabaseId, GameDbGameId};
use kchess_contracts::types::{GameDbEventPlayer, GameDbEventReport, GameDbEventResult};
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

use crate::DatabasePage;
use crate::core::AppCore;
use crate::loading::Loading;
use crate::theme::{Palette, radii};
use crate::widgets::{self, KeyboardFocus as _, Pressable as _};

pub(crate) const CROSSTABLE: usize = 16;
const PLACE: Pixels = px(28.);
const NAME: Pixels = px(168.);
const NUMBER: Pixels = px(48.);
const CELL: Pixels = px(26.);
const GAP: Pixels = px(2.);
const RATING_TO_GRID: Pixels = px(8.);
const ROW_AND_DIALOG_PADDING: Pixels = px(56.);

fn crosstable(players: usize) -> bool {
    (2..=CROSSTABLE).contains(&players)
}

fn width(players: usize) -> Pixels {
    let columns = if crosstable(players) {
        (PLACE + NAME + NUMBER * 4. + RATING_TO_GRID) + (CELL + GAP) * players as f32
    } else {
        PLACE + NAME + NUMBER * 5.
    };
    (columns + GAP * 6. + ROW_AND_DIALOG_PADDING)
        .max(kchess_ui::dialog_size::DialogSize::Medium.width())
}

pub(crate) fn points(halves: u32) -> String {
    match (halves / 2, halves % 2) {
        (0, 1) => "½".to_string(),
        (whole, 1) => format!("{whole}½"),
        (whole, _) => whole.to_string(),
    }
}

pub(crate) fn quarters(quarters: u32) -> String {
    let whole = quarters / 4;
    let part = ["", "¼", "½", "¾"][(quarters % 4) as usize];
    match (whole, part) {
        (0, "") => "0".to_string(),
        (0, part) => part.to_string(),
        (whole, part) => format!("{whole}{part}"),
    }
}

fn mark(result: &GameDbEventResult) -> &'static str {
    match result.half_points {
        2 => "1",
        1 => "½",
        _ => "0",
    }
}

fn summary(report: &GameDbEventReport) -> String {
    let dates = match (&report.first_date, &report.last_date) {
        (Some(first), Some(last)) if first != last => Some(format!("{first}–{last}")),
        (Some(date), _) | (_, Some(date)) => Some(date.clone()),
        _ => None,
    };
    [
        report.site.clone(),
        dates,
        Some(text::games_count(text::Count::of(report.games as f64))),
        Some(text::database::players_count(text::Count::of(
            report.players.len() as f64,
        ))),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<String>>()
    .join(" · ")
}

pub(crate) fn open(
    page: WeakEntity<DatabasePage>,
    database: String,
    game: u64,
    event: String,
    window: &mut Window,
    cx: &mut App,
) {
    let title = SharedString::from(event);
    let table = cx.new(|cx| EventTable::new(page, database, game, cx));
    widgets::open_dialog(window, cx, move |dialog, _, cx| {
        let players = table
            .read(cx)
            .report
            .as_ref()
            .map_or(0, |report| report.players.len());
        dialog
            .title(title.clone())
            .w(width(players))
            .child(table.clone())
    });
}

pub(crate) struct EventTable {
    list_scroll: widgets::NestedScroll,
    page: WeakEntity<DatabasePage>,
    database: String,
    report: Option<GameDbEventReport>,
    loading: Loading,
}

impl EventTable {
    fn new(
        page: WeakEntity<DatabasePage>,
        database: String,
        game: u64,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = EventTable {
            list_scroll: widgets::NestedScroll::new(),
            page,
            database: database.clone(),
            report: None,
            loading: Loading::default(),
        };
        let request = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::GameDbEvent {
                database: DatabaseId::new(database)?,
                game: GameDbGameId::new(game)?,
            })
        }));
        this.loading.load(
            cx,
            "database",
            |this| &mut this.loading,
            request,
            |this, answer, _| this.report = answer.ok(),
        );
        this
    }

    fn about(&self, name: String, window: &mut Window, cx: &mut App) {
        let (page, database) = (self.page.clone(), self.database.clone());
        window.close_dialog(cx);
        crate::report::open(page, database, name, window, cx);
    }

    fn open_game(
        &self,
        game: u64,
        white: String,
        black: String,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.close_dialog(cx);
        kchess_ui_board::analysis::open_database_game(
            self.database.clone(),
            game,
            white,
            black,
            window,
            cx,
        );
    }

    fn player_cell(
        &self,
        place: usize,
        player: &GameDbEventPlayer,
        label: String,
        cx: &Context<Self>,
        palette: &Palette,
    ) -> impl IntoElement + use<> {
        let name = player.name.clone();
        h_flex()
            .id(("event-player", place))
            .test_support()
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(label)
            .w(PLACE + NAME)
            .flex_none()
            .gap(space::XS)
            .px(space::XS)
            .py(space::XS)
            .rounded(radii::BOX)
            .cursor_pointer()
            .pressable(palette)
            .on_click(cx.listener(move |this, _, window, cx| this.about(name.clone(), window, cx)))
            .child(
                div()
                    .w(PLACE - px(4.))
                    .flex_none()
                    .text_color(palette.text_muted)
                    .child(format!("{}", place + 1)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(player.name.clone()),
            )
    }

    fn table(&self, report: &GameDbEventReport, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let muted = palette.text_muted;
        let count = report.players.len();
        let grid = crosstable(count);
        let number = |text: SharedString| div().w(NUMBER).flex_none().text_align_end().child(text);
        let header = h_flex()
            .gap(GAP)
            .px(space::XS)
            .text_color(muted)
            .child(
                div()
                    .w(PLACE + NAME)
                    .flex_none()
                    .child(text::database::PLAYER),
            )
            .child(number(text::database::RATING.text()))
            .when(grid, |row| {
                row.child(div().w(RATING_TO_GRID).flex_none())
                    .children((1..=count).map(|column| {
                        div()
                            .w(CELL)
                            .flex_none()
                            .text_center()
                            .child(column.to_string())
                    }))
            })
            .child(number(text::database::POINTS.text()))
            .when(!grid, |row| {
                row.child(number(SharedString::new_static("W–D–L")))
            })
            .child(number(SharedString::new_static("SB")))
            .child(number(text::database::PERF.text()));
        let rows = report.players.iter().enumerate().map(|(place, player)| {
            let label = text::database::points_won_drew_lost(
                place + 1,
                &player.name,
                points(player.half_points),
                player.wins,
                player.draws,
                player.losses,
            );
            let optional = |value: Option<u32>| -> SharedString {
                value
                    .map(|value| value.to_string())
                    .unwrap_or_default()
                    .into()
            };
            let record = format!("{}–{}–{}", player.wins, player.draws, player.losses);
            h_flex()
                .gap(GAP)
                .child(self.player_cell(place, player, label, cx, palette))
                .child(number(optional(player.rating)).text_color(muted))
                .when(grid, |row| {
                    row.child(div().w(RATING_TO_GRID).flex_none()).children(
                        (0..count).map(|opponent| self.cell(report, place, opponent, cx, palette)),
                    )
                })
                .child(number(points(player.half_points).into()))
                .when(!grid, |row| {
                    row.child(number(record.into()).text_color(muted))
                })
                .child(number(quarters(player.tiebreak_quarters).into()).text_color(muted))
                .child(number(optional(player.performance)).text_color(muted))
        });
        v_flex()
            .gap(space::XXS)
            .text_size(font::SMALL)
            .child(header)
            .children(rows)
    }

    fn cell(
        &self,
        report: &GameDbEventReport,
        place: usize,
        opponent: usize,
        cx: &Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let cell = div()
            .w(CELL)
            .flex_none()
            .h(px(24.))
            .rounded(radii::BOX)
            .flex()
            .justify_center()
            .items_center();
        if opponent == place {
            return cell.bg(palette.accented).into_any_element();
        }
        let player = &report.players[place];
        let other = report.players[opponent].name.clone();
        let results = player
            .results
            .iter()
            .filter(|result| result.opponent as usize == opponent)
            .map(|result| {
                let (white, black) = if result.white {
                    (player.name.clone(), other.clone())
                } else {
                    (other.clone(), player.name.clone())
                };
                let game = result.game;
                let score = points(u32::from(result.half_points));
                let label = match result.round.as_deref() {
                    Some(round) => {
                        text::database::against_in_round(&player.name, &other, round, &score)
                    }
                    None => text::database::against(&player.name, &other, &score),
                };
                div()
                    .id(SharedString::from(format!("event-result-{place}-{game}")))
                    .test_support()
                    .role(Role::Button)
                    .keyboard_focus(palette.primary)
                    .aria_label(label)
                    .px(space::XXS)
                    .rounded(radii::BOX)
                    .cursor_pointer()
                    .pressable(palette)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_game(game, white.clone(), black.clone(), window, cx)
                    }))
                    .child(mark(result))
            });
        cell.children(results).into_any_element()
    }
}

impl Render for EventTable {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let Some(report) = self.report.clone() else {
            let body = match self.loading.error() {
                Some(error) => div()
                    .text_color(palette.error)
                    .child(error.clone())
                    .into_any_element(),
                None => {
                    widgets::loading(text::database::READING_THE_EVENT, &palette).into_any_element()
                }
            };
            return v_flex().gap(space::M).child(body);
        };
        let summary = summary(&report);
        v_flex()
            .gap(space::L)
            .child(
                div()
                    .id("event-summary")
                    .test_support()
                    .aria_label(summary.clone())
                    .text_size(font::BODY)
                    .text_color(palette.text_muted)
                    .child(summary),
            )
            .child(
                widgets::nested_scroll(
                    v_flex().id("event-tables").max_h(px(560.)),
                    &self.list_scroll,
                )
                .gap(space::L)
                .child(self.table(&report, cx, &palette)),
            )
    }
}
