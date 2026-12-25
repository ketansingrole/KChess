#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![warn(unreachable_pub)]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_types,
        reason = "tests write their fixtures as JSON"
    )
)]

use kchess_hack as _;
use kchess_ui::relabel::Placeholder as _;
use kchess_ui::space;
use kchess_ui::text;

use kchess_ui::{icon, theme};
use kchess_ui_app::prefs::{self, ViewPreference};
use kchess_ui_app::{core, loading};
use kchess_ui_board::{live_game, widgets};
use kchess_ui_data::game_db;

mod event;
mod lichess;
mod manage;
mod merge;
mod player;
mod report;
use kchess_ui_data::database_target as target;
mod draw;
mod follow;
mod games;
mod search;
mod style;
mod tidy;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::input::InputState;
use gpui_kit::component::select::SelectState;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::types::{
    DatabasePreferences, GameDbQueryFields, GameDbResult, GameDbRow, GameDbSide, GameDbSort,
    GameDbStructure, GameDbTheme, Speed,
};
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::{ActionInfo, Page, PageAction, PageView};
use kchess_ui_nav::play_layout::{PAGE_BOTTOM, PAGE_TOP, side_padding};

use crate::game_db::GameDbHandle;
use crate::live_game::Refused;
use crate::loading::Loading;
use crate::theme::{Palette, radii};
use crate::widgets::Choice;
use search::{choices, sort_key, sort_of};

const PAGE_SIZES: [usize; 4] = [20, 50, 100, 200];
const SIDES: [(&str, kchess_ui::text::Message); 3] = [
    ("either", text::database::EITHER_SIDE),
    ("white", text::database::AS_WHITE),
    ("black", text::database::AS_BLACK),
];
const RATINGS: [(&str, kchess_ui::text::Message); 6] = [
    ("0", text::database::ANY_RATING),
    ("2000", text::database::BOTH_2000),
    ("2200", text::database::BOTH_2200),
    ("2400", text::database::BOTH_2400),
    ("2600", text::database::BOTH_2600),
    ("2700", text::database::BOTH_2700),
];
const SORTS: [(&str, kchess_ui::text::Message); 4] = [
    ("newest", text::database::NEWEST_FIRST),
    ("oldest", text::database::OLDEST_FIRST),
    ("rating", text::database::BEST_RATED_FIRST),
    ("interest", text::database::MOST_EXCITING_FIRST),
];
const RESULTS: [kchess_ui::text::Message; 4] = [
    text::database::ALL_2,
    text::database::WHITE_WON,
    text::database::DRAWS,
    text::database::BLACK_WON,
];
const SPEEDS: [(&str, kchess_ui::text::Message); 7] = [
    ("any", text::database::ANY_SPEED),
    (
        "ultraBullet",
        kchess_ui::text::Message::verbatim("UltraBullet"),
    ),
    ("bullet", text::SPEED_BULLET),
    ("blitz", text::SPEED_BLITZ),
    ("rapid", text::SPEED_RAPID),
    ("classical", text::SPEED_CLASSICAL),
    ("correspondence", text::SPEED_CORRESPONDENCE),
];
const STRUCTURES: [GameDbStructure; 5] = [
    GameDbStructure::IsolatedQueenPawn,
    GameDbStructure::HangingPawns,
    GameDbStructure::Carlsbad,
    GameDbStructure::MaroczyBind,
    GameDbStructure::Stonewall,
];
const THEMES: [GameDbTheme; 11] = [
    GameDbTheme::SpaceAdvantage,
    GameDbTheme::StrongSquare,
    GameDbTheme::PassedPawn,
    GameDbTheme::BishopPair,
    GameDbTheme::OpenFile,
    GameDbTheme::RookOnSeventh,
    GameDbTheme::KingAttack,
    GameDbTheme::ExchangeDown,
    GameDbTheme::OppositeCastling,
    GameDbTheme::OppositeBishops,
    GameDbTheme::QueenlessMiddlegame,
];
const MOST_MOVES: u32 = 600;
const MASTERS_LABEL: kchess_ui::text::Message = text::database::BROADCAST_GAMES_770_MB;
const MASTERS_BYTES: u64 = 770 * 1024 * 1024;
const TCEC_LABEL: kchess_ui::text::Message = text::database::ENGINE_GAMES_27_MB;
const TCEC_BYTES: u64 = 27 * 1024 * 1024;

fn stored(cx: &App) -> DatabasePreferences {
    prefs::get(cx).database.clone().unwrap_or_default()
}

fn store(cx: &mut App, change: impl FnOnce(&mut DatabasePreferences)) {
    let mut kept = stored(cx);
    change(&mut kept);
    prefs::set(cx, ViewPreference::Database(Some(kept)));
}

pub struct DatabasePage {
    focus: FocusHandle,
    database: Option<String>,
    listed: Vec<(String, String)>,
    read_from: Option<(u64, i64)>,
    database_select: Entity<SelectState<Vec<Choice>>>,
    player_input: Entity<InputState>,
    side_select: Entity<SelectState<Vec<Choice>>>,
    event_input: Entity<InputState>,
    from_input: Entity<InputState>,
    to_input: Entity<InputState>,
    rating_select: Entity<SelectState<Vec<Choice>>>,
    more: bool,
    min_moves_input: Entity<InputState>,
    max_moves_input: Entity<InputState>,
    speed_select: Entity<SelectState<Vec<Choice>>>,
    material_input: Entity<InputState>,
    pieces_input: Entity<InputState>,
    structure_select: Entity<SelectState<Vec<Choice>>>,
    theme_select: Entity<SelectState<Vec<Choice>>>,
    manoeuvre_input: Entity<InputState>,
    annotator_input: Entity<InputState>,
    comment_input: Entity<InputState>,
    speed: Option<Speed>,
    structure: Option<GameDbStructure>,
    theme: Option<GameDbTheme>,
    sort_select: Entity<SelectState<Vec<Choice>>>,
    size_select: Entity<SelectState<Vec<Choice>>>,
    side: GameDbSide,
    min_elo: Option<u32>,
    sort: GameDbSort,
    result: Option<GameDbResult>,
    position: Option<String>,
    page: usize,
    page_size: usize,
    games: Vec<GameDbRow>,
    total: usize,
    loading: Loading,
    asked: Option<GameDbQueryFields>,
    typing: Option<Task<()>>,
    refused: Refused,
    guessing: Option<Task<()>>,
    rows: ListState,
    _subscriptions: Vec<Subscription>,
}

fn size_choices(_: &App) -> Vec<Choice> {
    PAGE_SIZES
        .iter()
        .map(|size| Choice::new(size.to_string(), text::database::per_page(size)))
        .collect()
}

fn structure_choices(_: &App) -> Vec<Choice> {
    std::iter::once(Choice::new("any", text::database::ANY_STRUCTURE.text()))
        .chain(STRUCTURES.into_iter().map(|structure| {
            Choice::new(
                structure.as_str(),
                kchess_ui_data::game_db_list::structure_name(structure).text(),
            )
        }))
        .collect()
}

fn theme_choices(_: &App) -> Vec<Choice> {
    std::iter::once(Choice::new("any", text::database::ANY_THEME.text()))
        .chain(THEMES.into_iter().map(|theme| {
            Choice::new(
                theme.as_str(),
                kchess_ui_data::game_db_list::theme_name(theme).text(),
            )
        }))
        .collect()
}

impl DatabasePage {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let kept = stored(cx);
        let sort = sort_of(kept.sort.as_deref().unwrap_or("newest"));
        let page_size = kept
            .page_size
            .filter(|size| PAGE_SIZES.contains(size))
            .unwrap_or(PAGE_SIZES[0]);
        let database_select = cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));
        let side_select =
            cx.new(|cx| kchess_ui::relabel::select(|_| choices(&SIDES), None, window, cx));
        let rating_select =
            cx.new(|cx| kchess_ui::relabel::select(|_| choices(&RATINGS), None, window, cx));
        let sort_select =
            cx.new(|cx| kchess_ui::relabel::select(|_| choices(&SORTS), None, window, cx));
        let size_select = cx.new(|cx| kchess_ui::relabel::select(size_choices, None, window, cx));
        let speed_select =
            cx.new(|cx| kchess_ui::relabel::select(|_| choices(&SPEEDS), None, window, cx));
        let structure_select =
            cx.new(|cx| kchess_ui::relabel::select(structure_choices, None, window, cx));
        let theme_select = cx.new(|cx| kchess_ui::relabel::select(theme_choices, None, window, cx));
        for (select, value) in [
            (&side_select, "either".to_string()),
            (&rating_select, "0".to_string()),
            (&speed_select, "any".to_string()),
            (&structure_select, "any".to_string()),
            (&theme_select, "any".to_string()),
            (&sort_select, sort_key(sort).to_string()),
            (&size_select, page_size.to_string()),
        ] {
            select.update(cx, |state, cx| {
                state.set_selected_value(&SharedString::from(value), window, cx)
            });
        }
        let field = |placeholder: text::Message, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| {
                InputState::new(window, cx).placeholder_in_language(placeholder, window, cx)
            })
        };
        let player_input = field(text::database::PLAYER, window, cx);
        let event_input = field(text::database::EVENT, window, cx);
        let from_input = field(text::database::FROM_YEAR, window, cx);
        let to_input = field(text::database::TO_YEAR, window, cx);
        let min_moves_input = field(text::database::MIN_MOVES, window, cx);
        let max_moves_input = field(text::database::MAX_MOVES, window, cx);
        let material_input = field(text::database::MATERIAL_E_G_R_VS_B, window, cx);
        let pieces_input = field(text::database::PIECES_E_G_ND5_VS_E6, window, cx);
        let manoeuvre_input = field(text::database::MANOEUVRE_E_G_NF3_D2_F1, window, cx);
        let annotator_input = field(text::database::ANNOTATOR, window, cx);
        let comment_input = field(text::database::COMMENT_TEXT, window, cx);
        let mut page = DatabasePage {
            focus: cx.focus_handle(),
            database: kept.database,
            listed: Vec::new(),
            read_from: None,
            asked: None,
            typing: None,
            database_select,
            player_input,
            side_select,
            event_input,
            from_input,
            to_input,
            rating_select,
            more: false,
            min_moves_input,
            max_moves_input,
            speed_select,
            material_input,
            pieces_input,
            structure_select,
            theme_select,
            manoeuvre_input,
            annotator_input,
            comment_input,
            speed: None,
            structure: None,
            theme: None,
            sort_select,
            size_select,
            side: GameDbSide::Either,
            min_elo: None,
            sort,
            result: None,
            position: None,
            page: 0,
            page_size,
            games: Vec::new(),
            total: 0,
            loading: Loading::default(),
            refused: Refused::default(),
            guessing: None,
            rows: widgets::long_list_state(),
            _subscriptions: Vec::new(),
        };
        page.restore_filters(&kept.filters, window, cx);
        page._subscriptions = page.subscribe(window, cx);
        page.sync_databases(window, cx);
        page
    }
}

impl Focusable for DatabasePage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for DatabasePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let databases = self.databases(cx).len();
        let rows = if databases == 0 {
            0
        } else {
            self.listed_rows()
        };
        widgets::fit_long_list(&self.rows, rows);
        let page = cx.entity();
        div()
            .id("database-page")
            .track_focus(&self.focus)
            .size_full()
            .child(
                list(self.rows.clone(), move |index, window, cx| {
                    page.update(cx, |page, cx| page.render_item(index, rows, window, cx))
                })
                .size_full(),
            )
    }
}

impl DatabasePage {
    fn render_item(
        &mut self,
        index: usize,
        rows: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = *cx.global::<Palette>();
        let narrow = kchess_ui_nav::size_class::SizeClass::of_page(window).is_compact();
        let last = rows + 1;
        let sides = side_padding(window);
        if index == 0 {
            return div()
                .pt(PAGE_TOP)
                .px(sides)
                .child(self.render_head(narrow, cx, &palette))
                .into_any_element();
        }
        if index == last {
            let databases = self.databases(cx).len();
            return div()
                .pb(PAGE_BOTTOM)
                .px(sides)
                .when(databases > 0, |foot| {
                    foot.child(self.render_games_bottom(cx, &palette))
                })
                .into_any_element();
        }
        div()
            .px(sides)
            .child(
                widgets::card_part(widgets::CardPart::Middle, &palette).child(self.render_row(
                    index - 1,
                    narrow,
                    cx,
                    &palette,
                )),
            )
            .into_any_element()
    }

    fn render_head(&self, narrow: bool, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let databases = self.databases(cx).len();
        let busy = cx.global::<GameDbHandle>().0.read(cx).busy(cx);
        let chosen = (databases > 0).then(|| self.render_chosen(busy, cx, palette));
        let downloads = self.render_downloads(busy, cx, palette);
        let header = v_flex().gap(space::M).child(downloads).children(chosen);
        let body = if databases == 0 {
            v_flex()
                .id("database-empty")
                .test_support()
                .py(space::XXXL)
                .px(space::XL)
                .rounded(radii::BOX)
                .border_2()
                .border_dashed()
                .border_color(palette.border)
                .child(widgets::empty_state(
                    icon("database"),
                    text::database::NO_GAME_DATABASES,
                    text::database::DROP_A_PGN_FILE_HERE,
                    palette,
                ))
                .into_any_element()
        } else {
            self.render_games_top(narrow, cx, palette)
        };
        v_flex().gap(space::L).child(header).child(body)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Import,
    Player,
    Lichess,
    Masters,
    Tcec,
    Manage,
    ClearFilters,
}

impl PageAction for Action {
    fn info(&self) -> ActionInfo {
        match self {
            Action::Import => ActionInfo::new(
                "database:import",
                text::database::IMPORT_PGN,
                "import",
                "pgn file games database",
            ),
            Action::Player => ActionInfo::new(
                "database:player",
                text::database::DOWNLOAD_A_PLAYERS_GAMES,
                "user",
                "opponent prepare preparation lichess chess.com scout",
            ),
            Action::Lichess => ActionInfo::new(
                "database:lichess",
                text::database::DOWNLOAD_STRONG_LICHESS_GAMES,
                "download",
                "lichess rated month elite strong rating 2400 games",
            ),
            Action::Masters => ActionInfo::new(
                "database:masters",
                text::database::DOWNLOAD_BROADCAST_GAMES,
                "download",
                "masters broadcasts otb grandmaster update",
            ),
            Action::Tcec => ActionInfo::new(
                "database:tcec",
                text::database::DOWNLOAD_ENGINE_GAMES,
                "download",
                "tcec engines stockfish leela computer championship update",
            ),
            Action::Manage => ActionInfo::new(
                "database:manage",
                text::database::MANAGE_GAME_DATABASES,
                "hard-drive",
                "storage disk space size delete free",
            ),
            Action::ClearFilters => ActionInfo::new(
                "database:clear",
                text::database::CLEAR_FILTERS,
                "x",
                "reset all",
            ),
        }
    }
}

impl PageView for DatabasePage {
    const PAGE: Page = Page::Database;

    type Action = Action;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        DatabasePage::new(window, cx)
    }

    fn follow(&mut self, link: Link, window: &mut Window, cx: &mut Context<Self>) {
        match link {
            Link::GamesAt(fen) => self.show_position(fen, window, cx),
            Link::GamesWithStructure {
                database,
                player,
                structure,
            } => self.show_structure(database, player, structure, window, cx),
            Link::ManageDatabases => manage::open(window, cx),
            _ => {}
        }
    }

    fn search_fields(&self) -> Vec<Entity<InputState>> {
        vec![self.player_input.clone()]
    }

    fn actions(&self, cx: &App) -> Vec<Action> {
        let mut actions = Vec::new();
        if !cx.global::<GameDbHandle>().0.read(cx).busy(cx) {
            actions.push(Action::Import);
            actions.push(Action::Player);
            actions.push(Action::Lichess);
            actions.push(Action::Masters);
            actions.push(Action::Tcec);
        }
        actions.push(Action::Manage);
        if self.filtered(cx) {
            actions.push(Action::ClearFilters);
        }
        actions
    }

    fn act(this: &Entity<Self>, action: Action, window: &mut Window, cx: &mut App) {
        match action {
            Action::Import => game_db::choose_and_import(window, cx),
            Action::Player => player::open(None, window, cx),
            Action::Lichess => lichess::open(None, window, cx),
            Action::Masters => install_masters(window, cx),
            Action::Tcec => install_tcec(window, cx),
            Action::Manage => manage::open(window, cx),
            Action::ClearFilters => {
                this.update(cx, |page, cx| page.clear_filters(window, cx));
            }
        }
    }
}

pub(crate) fn open_game(database: String, row: &GameDbRow, window: &mut Window, cx: &mut App) {
    open_game_by_id(
        database,
        row.id,
        row.white.clone(),
        row.black.clone(),
        window,
        cx,
    );
}

fn open_game_by_id(
    database: String,
    game: u64,
    white: String,
    black: String,
    window: &mut Window,
    cx: &mut App,
) {
    kchess_ui_board::analysis::open_database_game(database, game, white, black, window, cx);
}

#[cfg(feature = "test-support")]
pub fn event_table(database: String, game: u64, event: String, window: &mut Window, cx: &mut App) {
    kchess_ui_nav::shell::show::<DatabasePage>(window, cx, move |_, window, cx| {
        event::open(cx.entity().downgrade(), database, game, event, window, cx)
    });
}

pub fn import_dropped(path: std::path::PathBuf, window: &mut Window, cx: &mut App) {
    game_db::import_with_room(path, window, cx);
}

pub(crate) fn install_masters(window: &mut Window, cx: &mut App) {
    game_db::with_room(
        Some(MASTERS_BYTES),
        text::database::DOWNLOAD_ANYWAY.as_str(),
        window,
        cx,
        |_, cx| {
            let db = cx.global::<GameDbHandle>().0.clone();
            db.update(cx, |db, cx| db.install_masters(cx));
        },
    );
}

pub(crate) fn install_tcec(window: &mut Window, cx: &mut App) {
    game_db::with_room(
        Some(TCEC_BYTES),
        text::database::DOWNLOAD_ANYWAY.as_str(),
        window,
        cx,
        |_, cx| {
            let db = cx.global::<GameDbHandle>().0.clone();
            db.update(cx, |db, cx| db.install_tcec(cx));
        },
    );
}

#[cfg(test)]
mod tests;
