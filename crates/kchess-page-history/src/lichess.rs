use crate::loading::{Epoch, Loading};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Disableable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::{GameAccount, GameId, GameIds};
use kchess_contracts::types::{
    GamePageQuery, GamePageQueryFields, GameResultFilter, Keyed, LichessGame, ProfileArea,
    ReviewSide, ReviewSummary,
};
use kchess_domain::variant::Setup;
use kchess_ui::direction::h_flex;
use kchess_ui::relabel::Placeholder as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui_app::log::ResultExt as _;
use serde_json::Number;
use shakmaty::Color;

use super::HistoryPage;
use crate::core::AppCore;
use crate::game::played::GameOrigin;
use crate::game::tree::TreeNode;
use crate::replay::GameReplay;
use crate::theme::Palette;
use crate::widgets::{self, Choice, Pill};
use kchess_ui::icon;
use kchess_ui_board::analysis::Opening;
use kchess_ui_board::game_rows::{RowDetail, game_row, result_of};
use kchess_ui_nav::page::Page;

const RESULTS: [(&str, kchess_ui::text::Message); 4] = [
    ("all", text::history::ALL),
    ("win", text::history::WINS),
    ("loss", text::history::LOSSES),
    ("draw", text::history::DRAWS),
];
const RATED: [(&str, kchess_ui::text::Message); 3] = [
    ("all", text::history::RATED_CASUAL),
    ("rated", text::history::RATED),
    ("casual", text::history::CASUAL),
];
const PAGE_SIZES: [usize; 5] = [10, 20, 30, 40, 50];

pub(crate) struct LichessTab {
    pub account: String,
    pub result: &'static str,
    pub rated: &'static str,
    pub search: String,
    pub page: usize,
    pub page_size: usize,
    pub games: Vec<LichessGame>,
    pub total: usize,
    pub loading: Loading,
    pub summaries: Keyed<ReviewSummary>,
    pub account_select: Entity<SelectState<Vec<Choice>>>,
    pub rated_select: Entity<SelectState<Vec<Choice>>>,
    pub size_select: Entity<SelectState<Vec<Choice>>>,
    pub search_input: Entity<InputState>,
    pub open: Option<(LichessGame, Entity<GameReplay>)>,
    pub opening: Epoch,
}

fn line_of(pgn: &str) -> Option<(Setup, Vec<String>)> {
    let variant = crate::game::pgn_variant(pgn)?;
    if !variant.standard_rules() {
        let line = kchess_domain::position::pgn_mainline(pgn, usize::MAX)?;
        let start = line.start?;
        let moves = line.moves.into_iter().map(|entry| entry.uci).collect();
        return Some((
            Setup {
                variant,
                fen: start,
            },
            moves,
        ));
    }
    let tree = TreeNode::from_pgn(pgn)?;
    let mut moves = Vec::new();
    let mut node = &tree;
    while let Some(next) = node.children.first() {
        moves.push(next.uci.clone());
        node = next;
    }
    Some((
        Setup {
            variant,
            fen: tree.fen.clone(),
        },
        moves,
    ))
}

pub(crate) fn new_tab(
    window: &mut Window,
    cx: &mut Context<HistoryPage>,
) -> (LichessTab, Vec<Subscription>) {
    use kchess_ui::text::history::{ALL_ACCOUNTS, OPPONENT_OR_OPENING};
    let account_select =
        cx.new(|cx| SelectState::new(vec![Choice::new("all", ALL_ACCOUNTS)], None, window, cx));
    let rated_select =
        cx.new(|cx| kchess_ui::relabel::select(|_| Choice::list(&RATED), None, window, cx));
    let sizes = |_: &App| -> Vec<Choice> {
        PAGE_SIZES
            .iter()
            .map(|size| Choice::new(size.to_string(), text::history::per_page(size)))
            .collect()
    };
    let size_select = cx.new(|cx| kchess_ui::relabel::select(sizes, None, window, cx));
    let search_input = cx.new(|cx| {
        InputState::new(window, cx).placeholder_in_language(OPPONENT_OR_OPENING, window, cx)
    });
    for (select, value) in [
        (&account_select, "all".to_string()),
        (&rated_select, "all".to_string()),
        (&size_select, "20".to_string()),
    ] {
        select.update(cx, |state, cx| {
            state.set_selected_value(&SharedString::from(value), window, cx)
        });
    }
    let page = cx.weak_entity();
    let subscriptions = vec![
        cx.subscribe(&search_input, |this, input, event: &InputEvent, cx| {
            if let InputEvent::Change = event {
                let search = input.read(cx).value().trim().to_string();
                if search != this.lichess.search {
                    this.lichess.search = search;
                    this.lichess.page = 0;
                    this.load_lichess(cx);
                }
            }
        }),
        cx.subscribe(
            &account_select,
            |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    this.lichess.account = value.to_string();
                    this.lichess.page = 0;
                    this.load_lichess(cx);
                }
            },
        ),
        cx.subscribe(
            &rated_select,
            |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    this.lichess.rated = RATED
                        .iter()
                        .find(|(key, _)| *key == value.as_ref())
                        .map_or("all", |(key, _)| *key);
                    this.lichess.page = 0;
                    this.load_lichess(cx);
                }
            },
        ),
        cx.subscribe(
            &size_select,
            |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    this.lichess.page_size = value.parse().unwrap_or(20);
                    this.lichess.page = 0;
                    this.load_lichess(cx);
                }
            },
        ),
        crate::core::profile_changes(cx, &[ProfileArea::LichessGames], move |cx| {
            page.update(cx, |this, cx| this.show_first_games(cx)).ok();
        }),
        cx.observe(&crate::accounts::handle(cx), |this, _, cx| {
            this.load_lichess(cx);
            this.account_changed(cx);
        }),
        crate::accounts::on_sign_in(cx, HistoryPage::signed_in),
    ];
    (
        LichessTab {
            account: "all".into(),
            result: "all",
            rated: "all",
            search: String::new(),
            page: 0,
            page_size: 20,
            games: Vec::new(),
            total: 0,
            loading: Loading::default(),
            summaries: Keyed::default(),
            account_select,
            rated_select,
            size_select,
            search_input,
            open: None,
            opening: Epoch::default(),
        },
        subscriptions,
    )
}

impl LichessTab {
    fn loading_first_page(&self) -> bool {
        self.loading.busy() && self.games.is_empty()
    }

    fn has_a_page(&self) -> bool {
        !self.loading_first_page() && self.loading.error().is_none()
    }
}

impl HistoryPage {
    fn show_first_games(&mut self, cx: &mut Context<Self>) {
        if self.lichess.total == 0 && !self.lichess_filtered() {
            self.load_lichess(cx);
        }
    }

    pub(super) fn load_lichess(&mut self, cx: &mut Context<Self>) {
        let tab = &mut self.lichess;
        let turn = tab.loading.start();
        let query = GamePageQueryFields {
            account: (tab.account != "all").then(|| tab.account.clone()),
            result: GameResultFilter::ALL
                .iter()
                .copied()
                .find(|result| result.as_str() == tab.result),
            rated: (tab.rated != "all").then_some(tab.rated == "rated"),
            search: (!tab.search.is_empty()).then(|| tab.search.clone()),
            offset: (tab.page * tab.page_size) as u64,
            limit: tab.page_size as u64,
        };
        let core = cx.global::<AppCore>().clone();
        let page = core.lookup(calls::build(|| {
            Ok(calls::GamePage {
                query: GamePageQuery::new(query)?,
            })
        }));
        let task = cx.spawn(async move |this, cx| {
            let page = page.await;
            let ids: Vec<String> = page
                .as_ref()
                .map(|page| page.games.iter().map(|game| game.id.clone()).collect())
                .unwrap_or_default();
            let summaries = if ids.is_empty() {
                None
            } else {
                core.lookup(calls::build(|| {
                    Ok(calls::ReviewSummaries {
                        ids: GameIds::new(ids)?,
                    })
                }))
                .await
                .warn_on_err()
            };
            this.update(cx, |this, cx| {
                let tab = &mut this.lichess;
                if !tab.loading.settle(turn, "history", &page) {
                    return;
                }
                if let Ok(page) = page {
                    tab.total = usize::try_from(page.total).unwrap_or_default();
                    tab.games = page.games;
                    let pages = tab.total.div_ceil(tab.page_size).max(1);
                    if tab.page >= pages {
                        tab.page = pages - 1;
                        this.load_lichess(cx);
                        return;
                    }
                }
                if let Some(summaries) = summaries {
                    tab.summaries = summaries;
                }
                cx.notify();
            })
            .ok();
        });
        self.lichess.loading.hold(task);
    }

    pub(super) fn set_lichess_account(
        &mut self,
        account: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.lichess.account = account.clone();
        self.lichess.page = 0;
        self.lichess.account_select.update(cx, |state, cx| {
            state.set_selected_value(&SharedString::from(account), window, cx)
        });
        self.load_lichess(cx);
    }

    fn choose_result(&mut self, result: &'static str, cx: &mut Context<Self>) {
        self.lichess.result = result;
        self.lichess.page = 0;
        self.load_lichess(cx);
    }

    pub(super) fn sync_lichess(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let account = (self.lichess.account != "all").then(|| self.lichess.account.clone());
        let chesscom = account
            .as_deref()
            .and_then(kchess_domain::chesscom::username_of)
            .map(str::to_string);
        crate::accounts::handle(cx).update(cx, |accounts, cx| match chesscom {
            Some(name) => accounts.sync_chesscom(Some(name), window, cx),
            None => accounts.sync(account, window, cx),
        });
    }

    pub(super) fn lichess_filtered(&self) -> bool {
        let tab = &self.lichess;
        tab.account != "all" || tab.result != "all" || tab.rated != "all" || !tab.search.is_empty()
    }

    pub(super) fn clear_lichess_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tab = &mut self.lichess;
        tab.account = "all".into();
        tab.result = "all";
        tab.rated = "all";
        tab.search.clear();
        tab.page = 0;
        tab.search_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        for select in [&tab.account_select, &tab.rated_select] {
            select.update(cx, |state, cx| {
                state.set_selected_value(&SharedString::from("all"), window, cx)
            });
        }
        self.load_lichess(cx);
    }

    #[doc(hidden)]
    pub fn open_lichess(&mut self, game: LichessGame, window: &mut Window, cx: &mut Context<Self>) {
        let opening = self.lichess.opening.start();
        self.want_bookmarks(cx);
        let read = if game.pgn.is_some() {
            None
        } else {
            Some(cx.global::<AppCore>().lookup(calls::build(|| {
                Ok(calls::GamePgn {
                    account: GameAccount::new(game.account.clone())?,
                    id: GameId::new(game.id.clone())?,
                })
            })))
        };
        let task = cx.spawn_in(window, async move |this, cx| {
            let pgn = match read {
                Some(read) => read.await.warn_on_err().flatten(),
                None => game.pgn.clone(),
            };
            this.update_in(cx, |this, window, cx| {
                if !this.lichess.opening.is_current(opening) {
                    return;
                }
                let Some((setup, moves)) = pgn.as_deref().and_then(line_of) else {
                    this.message = Some(text::history::THAT_GAME_COULD_NOT_BE_READ.into());
                    cx.notify();
                    return;
                };
                let color = game.color;
                let account = game.account.clone();
                let opponent = game.opponent.clone();
                let replay =
                    cx.new(|cx| GameReplay::new(setup, moves, color, account, opponent, cx));
                window.focus(&replay.read(cx).focus_handle(cx), cx);
                let mut game = game.clone();
                game.pgn = pgn;
                this.lichess.open = Some((game, replay));
                this.message = None;
                this.redo = None;
                cx.notify();
            })
            .ok();
        });
        self.lichess.opening.hold(task);
    }

    fn lichess_neighbour(&self, step: isize) -> Option<LichessGame> {
        let (open, _) = self.lichess.open.as_ref()?;
        let games = &self.lichess.games;
        let at = games.iter().position(|game| game.id == open.id)?;
        games
            .get(usize::try_from(at as isize + step).ok()?)
            .cloned()
    }

    fn step_lichess(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(game) = self.lichess_neighbour(step) {
            self.open_lichess(game, window, cx);
        }
    }

    #[doc(hidden)]
    pub fn close_lichess(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_lichess_game();
        self.redo = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn side_of(&self, game: &LichessGame) -> Option<ReviewSide> {
        let summary = self.lichess.summaries.get(&game.id)?;
        Some(match game.color {
            Color::White => summary.white.clone(),
            Color::Black => summary.black.clone(),
        })
    }

    pub(super) fn sync_account_choices(&self, window: &mut Window, cx: &mut Context<Self>) {
        let accounts = crate::accounts::handle(cx).read(cx).with_chesscom();
        let mut choices = vec![Choice::new("all", text::history::ALL_ACCOUNTS)];
        choices.extend(crate::accounts::account_choices(&accounts));
        crate::accounts::fill_account_select(
            &self.lichess.account_select,
            choices,
            &self.lichess.account,
            window,
            cx,
        );
    }

    fn review_line(&self, game: &LichessGame) -> Option<String> {
        self.side_of(game).map(|side| {
            let mut parts = Vec::new();
            if let Some(accuracy) = side.accuracy.as_ref().and_then(Number::as_f64) {
                parts.push(text::history::accuracy_2(&accuracy));
            }
            parts.extend(
                crate::reviews::judgment_counts(&side)
                    .into_iter()
                    .map(|(_, text)| text),
            );
            parts.join(" · ")
        })
    }

    pub(super) fn render_lichess_open(
        &self,
        game: &LichessGame,
        replay: &Entity<GameReplay>,
        window: &Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let outcome = result_of(game);
        let account = game.account.clone();
        let opponent = game.opponent.clone();
        let date = crate::game::game_date(game.created_at as f64);
        let opening = game.opening.clone();
        let review_line = self.review_line(game);
        let reviewed = game.clone();
        let pgn = game.pgn.as_deref().unwrap_or_default();
        let replay_handle = replay.clone();
        v_flex()
            .size_full()
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(space::S)
                    .px(kchess_ui_nav::play_layout::side_padding(window))
                    .pt(kchess_ui_nav::play_layout::PAGE_TOP)
                    .child(
                        Button::new("lichess-previous-game")
                            .ghost()
                            .small()
                            .size(kchess_ui::widgets::ICON_TARGET)
                            .icon(icon("chevron-left"))
                            .tooltip(text::history::PREVIOUS_GAME)
                            .accessibility_label(text::history::PREVIOUS_GAME)
                            .disabled(self.lichess_neighbour(-1).is_none())
                            .on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.step_lichess(-1, window, cx)
                                }),
                            ),
                    )
                    .child(
                        Button::new("lichess-next-game")
                            .ghost()
                            .small()
                            .size(kchess_ui::widgets::ICON_TARGET)
                            .icon(icon("chevron-right"))
                            .tooltip(text::history::NEXT_GAME)
                            .accessibility_label(text::history::NEXT_GAME)
                            .disabled(self.lichess_neighbour(1).is_none())
                            .on_click(
                                cx.listener(|this, _, window, cx| this.step_lichess(1, window, cx)),
                            ),
                    )
                    .child(kchess_ui_board::game_rows::badge(outcome, None, palette))
                    .child(
                        h_flex()
                            .gap(space::XS)
                            .text_size(font::LARGE)
                            .child(div().font_weight(FontWeight::MEDIUM).child(account))
                            .child(text::history::VS)
                            .child(div().font_weight(FontWeight::MEDIUM).child(opponent))
                            .child(div().text_color(palette.text_muted).child(match opening {
                                Some(opening) => format!("· {date} · {opening}"),
                                None => format!("· {date}"),
                            })),
                    )
                    .children(review_line.filter(|line| !line.is_empty()).map(|line| {
                        div()
                            .text_size(font::BODY)
                            .text_color(palette.text_muted)
                            .child(line)
                    }))
                    .child(self.bookmark_button(game, cx))
                    .child(
                        Button::new("lichess-review")
                            .outline()
                            .small()
                            .disabled(!crate::game::pgn_analysable(pgn))
                            .icon(icon("chart-line"))
                            .label(text::NAV_REVIEW)
                            .on_click(move |_, window, cx| {
                                let ply = replay_handle.read(cx).ply();
                                open_review(reviewed.clone(), ply, window, cx);
                            }),
                    ),
            )
            .child(div().flex_1().min_h_0().child(replay.clone()))
            .into_any_element()
    }

    pub(super) fn render_lichess(
        &mut self,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let accounts = crate::accounts::handle(cx);
        let (count, has_accounts, busy) = {
            let accounts = accounts.read(cx);
            (
                usize::try_from(accounts.game_count()).unwrap_or_default(),
                accounts.can_sync(),
                accounts.working(),
            )
        };
        let sync = Button::new("lichess-sync")
            .outline()
            .icon(icon("refresh-cw"))
            .label(text::SYNC_GAMES)
            .loading(busy)
            .disabled(busy)
            .on_click(cx.listener(|this, _, window, cx| this.sync_lichess(window, cx)));
        if count == 0 && self.lichess.total == 0 && !self.lichess_filtered() {
            let body = lichess_empty(has_accounts, sync, palette);
            return widgets::card(palette)
                .py(space::XXXL)
                .child(body)
                .into_any_element();
        }
        let tab = &self.lichess;
        let toolbar = self.render_lichess_toolbar(sync, cx, palette);
        let paged = tab.has_a_page();
        let body = self.render_lichess_games(cx, palette);
        let pages = tab.total.div_ceil(tab.page_size).max(1);
        let pager = div().pt(space::M).child(
            widgets::pager(
                "lichess",
                tab.page,
                pages,
                cx.listener(|this, page: &usize, _, cx| {
                    this.lichess.page = *page;
                    this.load_lichess(cx);
                }),
            )
            .range(tab.page_size, tab.total)
            .page_size(&tab.size_select),
        );
        v_flex()
            .gap(space::L)
            .child(toolbar)
            .child(
                widgets::card(palette)
                    .p(space::M)
                    .child(body)
                    .when(paged, |card| card.child(pager)),
            )
            .into_any_element()
    }

    fn render_lichess_toolbar(&self, sync: Button, cx: &Context<Self>, palette: &Palette) -> Div {
        let tab = &self.lichess;
        let filtered = self.lichess_filtered();
        let accounts = crate::accounts::handle(cx);
        let chosen = RESULTS
            .iter()
            .position(|(key, _)| *key == tab.result)
            .unwrap_or_default();
        let results = widgets::pills(
            "lichess-result",
            RESULTS
                .iter()
                .map(|(_, label)| Pill::labelled(*label))
                .collect(),
            chosen,
            {
                let page = cx.entity().downgrade();
                move |index, _, cx| {
                    page.update(cx, |this, cx| this.choose_result(RESULTS[index].0, cx))
                        .ok();
                }
            },
            true,
            palette,
        );
        let more_than_one_account = accounts.read(cx).with_chesscom().len() > 1;
        h_flex()
            .flex_wrap()
            .gap(space::S)
            .when(more_than_one_account, |row| {
                row.child(div().w(px(180.)).child(
                    Select::new(&tab.account_select).accessibility_label(text::history::ACCOUNT),
                ))
            })
            .child(results)
            .child(div().w(px(160.)).child(
                Select::new(&tab.rated_select).accessibility_label(text::history::RATED_OR_CASUAL),
            ))
            .child(div().w(px(200.)).child(widgets::search_input(
                &tab.search_input,
                text::history::SEARCH_BY_OPPONENT_OR_OPENING,
            )))
            .when(filtered, |row| {
                row.child(
                    Button::new("lichess-clear")
                        .ghost()
                        .icon(icon("x"))
                        .label(text::history::CLEAR_FILTERS)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.clear_lichess_filters(window, cx)
                        })),
                )
            })
            .child(div().flex_1())
            .child(sync)
    }

    fn render_lichess_games(&self, cx: &Context<Self>, palette: &Palette) -> AnyElement {
        let tab = &self.lichess;
        if tab.loading_first_page() {
            div()
                .p(space::XXL)
                .child(widgets::loading_rows(
                    "history-games-loading",
                    text::history::LOADING_GAMES,
                    6,
                    palette,
                ))
                .into_any_element()
        } else if let Some(error) = tab.loading.error() {
            div()
                .p(space::XXL)
                .text_color(palette.error)
                .child(error.clone())
                .into_any_element()
        } else if tab.games.is_empty() {
            widgets::empty_state(
                icon("search"),
                text::history::NO_GAMES_MATCH_THESE_FILTERS,
                text::history::CLEAR_A_FILTER_OR_CHOOSE_A,
                palette,
            )
            .child(
                h_flex().mt(space::S).child(
                    Button::new("lichess-clear-empty")
                        .outline()
                        .label(text::history::CLEAR_FILTERS)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.clear_lichess_filters(window, cx)
                        })),
                ),
            )
            .into_any_element()
        } else {
            let compact = self.narrow();
            let detail = if compact {
                RowDetail::Brief
            } else {
                RowDetail::Full
            };
            let head = h_flex()
                .id("lichess-games-head")
                .test_support()
                .px(space::M)
                .pb(space::S)
                .gap(space::M)
                .text_size(font::CAPTION)
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.text_muted)
                .child(div().w(px(72.)).child(text::history::RESULT.heading()))
                .child(div().flex_1().child(text::history::OPPONENT.heading()))
                .child(div().w(px(90.)).child(text::puzzles::MODE.heading()))
                .child(div().w(px(80.)).child(text::puzzles::RATING.heading()))
                .child(div().w(px(110.)).child(text::puzzles::ACCURACY.heading()))
                .child(div().w(px(100.)).child(text::history::DATE.heading()));
            let rows: Vec<AnyElement> = tab
                .games
                .iter()
                .enumerate()
                .map(|(index, game)| {
                    let chosen = game.clone();
                    let page = cx.entity().downgrade();
                    game_row(
                        ("lichess-game", index),
                        game,
                        self.side_of(game),
                        detail,
                        move |window, cx| {
                            page.update(cx, |this, cx| {
                                this.open_lichess(chosen.clone(), window, cx)
                            })
                            .ok();
                        },
                        palette,
                    )
                })
                .collect();
            v_flex()
                .when(!compact, |list| list.child(head))
                .children(rows)
                .into_any_element()
        }
    }
}

fn lichess_empty(has_accounts: bool, sync: Button, palette: &Palette) -> Div {
    if has_accounts {
        widgets::empty_state(
            icon("history"),
            text::history::NO_SAVED_ONLINE_GAMES,
            text::history::SYNC_GAMES_TO_GET_STARTED,
            palette,
        )
        .child(h_flex().mt(space::M).child(sync))
    } else {
        widgets::empty_state(
            icon("history"),
            text::history::NO_SAVED_ONLINE_GAMES,
            text::history::FOLLOW_A_LICHESS_PLAYER_OR_ADD,
            palette,
        )
        .child(
            h_flex()
                .mt(space::M)
                .gap(space::S)
                .child(
                    Button::new("lichess-follow")
                        .primary()
                        .icon(icon("user-plus"))
                        .label(text::history::FOLLOW_A_PLAYER)
                        .on_click(|_, window, cx| {
                            kchess_ui_nav::shell::open(Page::Friends, window, cx)
                        }),
                )
                .child(
                    Button::new("history-chesscom")
                        .outline()
                        .label(text::history::ADD_CHESS_COM)
                        .on_click(|_, window, cx| {
                            kchess_ui_nav::shell::open_settings(
                                kchess_ui_nav::sections::Section::Accounts,
                                window,
                                cx,
                            )
                        }),
                )
                .child(
                    Button::new("lichess-analyse")
                        .outline()
                        .label(text::history::ANALYSE_A_PGN)
                        .on_click(|_, window, cx| {
                            kchess_ui_nav::shell::open(Page::Analysis, window, cx)
                        }),
                ),
        )
    }
}

pub(super) fn open_review(game: LichessGame, ply: usize, window: &mut Window, cx: &mut App) {
    let origin = GameOrigin::synced(&game);
    let color = game.color;
    let Some(pgn) = game.pgn else {
        return;
    };
    kchess_ui_board::analysis::open(
        kchess_ui_board::analysis::Open::Pgn {
            pgn,
            opening: Opening {
                ply,
                orientation: Some(color),
                origin: Some(origin),
                review: true,
            },
            unreadable: false,
        },
        window,
        cx,
    );
}

#[cfg(test)]
mod tests {
    use super::{line_of, result_of};
    use kchess_contracts::types::LichessGame;
    use kchess_domain::variant::Variant;
    use serde_json::json;

    #[test]
    fn a_game_reads_from_its_accounts_side() {
        let game = |color: &str, winner: Option<&str>| -> LichessGame {
            let mut game = json!({
                "id": "g", "account": "a", "createdAt": 0, "lastMoveAt": 0, "rated": true,
                "speed": "blitz", "perf": "blitz", "status": "mate", "color": color,
                "opponent": "b", "moves": "",
            });
            if let Some(winner) = winner {
                game["winner"] = json!(winner);
            }
            serde_json::from_value(game).unwrap()
        };
        assert_eq!(result_of(&game("white", Some("white"))), "win");
        assert_eq!(result_of(&game("black", Some("white"))), "loss");
        assert_eq!(result_of(&game("black", None)), "draw");
    }

    #[test]
    fn a_pgn_gives_the_replay_its_line() {
        let (setup, moves) = line_of("1. e4 e5 2. Nf3 (2. Bc4) Nc6 *").unwrap();
        assert_eq!(moves, vec!["e2e4", "e7e5", "g1f3", "b8c6"]);
        assert_eq!(setup.variant, Variant::Standard);
        let (setup, moves) =
            line_of("[Variant \"Atomic\"]\n\n1. e4 e5 2. Qh5 Nc6 3. Qxf7# *").unwrap();
        assert_eq!(setup.variant, Variant::Atomic);
        assert_eq!(moves.len(), 5);
        let (setup, moves) =
            line_of("[Variant \"Crazyhouse\"]\n\n1. e4 d5 2. exd5 Qxd5 3. P@e3 *").unwrap();
        assert_eq!(setup.variant, Variant::Crazyhouse);
        assert_eq!(moves.last().map(String::as_str), Some("P@e3"));
    }
}
