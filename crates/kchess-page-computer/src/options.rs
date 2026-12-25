use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{IndexPath, WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::types::EngineLevel;
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use shakmaty::Color;

use crate::board::{BoardState, ChessBoard};
use crate::game::chess960;
use crate::game::new_game::{self, Choices};
use crate::game_db::GameDbHandle;
use crate::theme::Palette;
use crate::widgets;
use kchess_contracts::calls;
use kchess_contracts::check::{DatabaseId, PlayerName};
use kchess_contracts::types::DatabaseSource;
use kchess_domain::games::Clock;
use kchess_domain::games::computer::{Opponent, Sparring};
use kchess_domain::games::human;
use kchess_domain::variant::{Setup, Variant};
use kchess_ui_app::core::AppCore;
use kchess_ui_app::log::ResultExt as _;

const INITIAL_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Start {
    Standard,
    Chess960,
    Variant,
    Fen,
}

fn fairy_variants() -> impl Iterator<Item = Variant> {
    Variant::ALL
        .iter()
        .copied()
        .filter(|variant| !variant.standard_rules())
}

pub(crate) fn variant_placeholder(variant: Option<Variant>) -> String {
    variant.map_or_else(
        || text::computer::VARIANT_START.into(),
        new_game::start_label,
    )
}

pub(crate) struct Chosen {
    pub setup: Setup,
    pub clock: Option<Clock>,
    pub color: Color,
    pub level: EngineLevel,
    pub opponent: Opponent,
}

pub(crate) struct GameOptions {
    start: Start,
    variant: Choices,
    variant_fen: Entity<InputState>,
    number: Entity<InputState>,
    fen: Entity<InputState>,
    clock: Choices,
    color: Choices,
    level: Choices,
    levels: Vec<EngineLevel>,
    opponent: Choices,
    opponents: Vec<Sparring>,
    rating_lookup: Option<Task<()>>,
    preview: Entity<ChessBoard>,
    on_start: OnStart,
    _subscriptions: Vec<Subscription>,
}

type OnStart = Box<dyn Fn(Chosen, &mut Window, &mut App)>;

pub(crate) struct Current {
    pub setup: Setup,
    pub clock: Option<Clock>,
    pub color: Color,
    pub level: EngineLevel,
    pub opponent: Opponent,
}

impl GameOptions {
    pub(crate) fn new(
        current: Current,
        levels: (Vec<EngineLevel>, Vec<SharedString>),
        on_start: impl Fn(Chosen, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> GameOptions {
        let variant = current.setup.variant;
        let fen = current.setup.fen.clone();
        let start = start_of(variant, &fen);
        let variant_row = fairy_variants()
            .position(|fairy| fairy == variant)
            .unwrap_or(0);
        let variant_select = new_game::variant_select(fairy_variants, variant_row, window, cx);
        let number = cx.new(|cx| {
            let mut input = InputState::new(window, cx);
            input.set_value("518", window, cx);
            input
        });
        let fen_input = cx.new(|cx| {
            let mut input = InputState::new(window, cx)
                .placeholder("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1");
            if start == Start::Fen {
                input.set_value(fen.clone(), window, cx);
            }
            input
        });
        let default_fen = variant.default_fen();
        let variant_fen = cx.new(|cx| {
            let mut input = InputState::new(window, cx)
                .placeholder(variant_placeholder(fairy_variants().nth(variant_row)));
            if start == Start::Variant && default_fen != fen {
                input.set_value(fen.clone(), window, cx);
            }
            input
        });
        let clock = clock_select(current.clock, window, cx);
        let color = cx.new(|cx| {
            SelectState::new(
                vec![text::SIDE_WHITE.into(), text::SIDE_BLACK.into()],
                Some(IndexPath::new(usize::from(current.color == Color::Black))),
                window,
                cx,
            )
        });
        let (ids, labels) = levels;
        let level_row = ids.iter().position(|id| *id == current.level);
        let level =
            cx.new(|cx| SelectState::new(labels, level_row.map(IndexPath::new), window, cx));
        let (opponents, opponent) = opponent_select(&current.opponent, window, cx);
        let preview = cx.new(|_| ChessBoard::new(preview_state(&chess960(518))));
        let subscriptions = subscribe(
            &opponent,
            &number,
            &variant_select,
            &variant_fen,
            window,
            cx,
        );
        let mut options = GameOptions {
            start,
            variant: variant_select,
            variant_fen,
            number,
            fen: fen_input,
            clock,
            color,
            level,
            levels: ids,
            opponent,
            opponents,
            rating_lookup: None,
            preview,
            on_start: Box::new(on_start),
            _subscriptions: subscriptions,
        };
        if start == Start::Chess960
            && let Some(n) = new_game::chess960_number(&fen)
        {
            options
                .number
                .update(cx, |input, cx| input.set_value(n.to_string(), window, cx));
        }
        options.refresh_preview(cx);
        options
    }

    fn opponent(&self, cx: &App) -> Opponent {
        let Some(row) = self.opponent.read(cx).selected_index(cx).map(|at| at.row) else {
            return Opponent::Engine;
        };
        let Some(row) = row.checked_sub(1) else {
            return Opponent::Engine;
        };
        if let Some(band) = human::BANDS.get(row) {
            return Opponent::People(*band);
        }
        self.opponents
            .get(row - human::BANDS.len())
            .cloned()
            .map_or(Opponent::Engine, Opponent::Player)
    }

    fn match_rating(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Opponent::Player(sparring) = self.opponent(cx) else {
            self.rating_lookup = None;
            return;
        };
        let report = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::GameDbPlayer {
                database: DatabaseId::new(sparring.database)?,
                name: PlayerName::new(sparring.player)?,
            })
        }));
        self.rating_lookup = Some(cx.spawn_in(window, async move |this, cx| {
            let Some(report) = report.await.warn_on_err() else {
                return;
            };
            let Some(rating) = report.ratings.last().map(|rating| rating.rating) else {
                return;
            };
            this.update_in(cx, |this, window, cx| {
                let Some(level) =
                    kchess_domain::training::engine_levels::nearest(&this.levels, rating)
                else {
                    return;
                };
                let row = this.levels.iter().position(|id| *id == level);
                this.level.update(cx, |select, cx| {
                    select.set_selected_index(row.map(IndexPath::new), window, cx)
                });
                cx.notify();
            })
            .ok();
        }));
    }

    fn number960(&self, cx: &App) -> Option<i64> {
        new_game::number960(&self.number.read(cx).value())
    }

    fn chosen_variant(&self, cx: &App) -> Option<Variant> {
        fairy_variants().nth(new_game::row(&self.variant, cx))
    }

    fn refresh_preview(&mut self, cx: &mut Context<Self>) {
        let fen = chess960(self.number960(cx).unwrap_or(518));
        let state = preview_state(&fen);
        self.preview
            .update(cx, |board, cx| board.set_state(state, cx));
        cx.notify();
    }

    fn variant_fen(&self, cx: &App) -> Option<String> {
        let text = self.variant_fen.read(cx).value().trim().to_string();
        (!text.is_empty()).then_some(text)
    }

    fn fen_problem(&self, cx: &App) -> Option<SharedString> {
        if self.start == Start::Variant {
            let variant = self.chosen_variant(cx)?;
            let fen = self.variant_fen(cx)?;
            return crate::game::setup_problem(variant, &fen)
                .map(|problem| text::said(&problem).into());
        }
        if self.start != Start::Fen {
            return None;
        }
        let text = self.fen.read(cx).value().trim().to_string();
        if text.is_empty() {
            return Some(text::computer::PASTE_A_FEN_OR_SET_UP.into());
        }
        crate::game::setup_problem(Variant::Standard, &text)
            .map(|problem| text::said(&problem).into())
    }

    fn number_problem(&self, cx: &App) -> Option<SharedString> {
        (self.start == Start::Chess960 && self.number960(cx).is_none())
            .then(|| text::computer::ENTER_A_NUMBER_FROM_0_TO.into())
    }

    fn chosen(&self, cx: &App) -> Chosen {
        let setup = match self.start {
            Start::Standard => Setup::standard(),
            Start::Chess960 => Setup {
                variant: Variant::Chess960,
                fen: chess960(self.number960(cx).unwrap_or(518)),
            },
            Start::Variant => {
                let variant = self.chosen_variant(cx).unwrap_or(Variant::Crazyhouse);
                let fen = self
                    .variant_fen(cx)
                    .unwrap_or_else(|| variant.default_fen());
                Setup { variant, fen }
            }
            Start::Fen => crate::game::setup_from_fen(self.fen.read(cx).value().trim()),
        };
        let row = |select: &Choices| new_game::row(select, cx);
        let clock = new_game::clock_at(row(&self.clock))
            .map(|(minutes, increment)| Clock { minutes, increment });
        Chosen {
            setup,
            clock,
            color: if row(&self.color) == 1 {
                Color::Black
            } else {
                Color::White
            },
            level: self
                .levels
                .get(row(&self.level))
                .copied()
                .unwrap_or(EngineLevel::Club),
            opponent: if self.start == Start::Standard {
                self.opponent(cx)
            } else {
                Opponent::Engine
            },
        }
    }

    fn begin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.fen_problem(cx).is_some() || self.number_problem(cx).is_some() {
            return;
        }
        let chosen = self.chosen(cx);
        window.close_dialog(cx);
        (self.on_start)(chosen, window, cx);
    }

    fn randomize(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if new_game::draw_number(&self.number, window, cx) {
            self.refresh_preview(cx);
        }
    }

    fn render_start(&self, selected: Start, palette: &Palette, cx: &Context<Self>) -> AnyElement {
        widgets::field(
            text::computer::START_FROM.as_str(),
            {
                let options = cx.entity().downgrade();
                widgets::pill_tabs(
                    "start",
                    vec![
                        (Start::Standard, None, text::computer::STANDARD.into()),
                        (Start::Chess960, None, text::computer::CHESS960.into()),
                        (Start::Variant, None, text::computer::VARIANT.into()),
                        (Start::Fen, None, text::computer::A_POSITION.into()),
                    ],
                    selected,
                    move |start, _, cx| {
                        options
                            .update(cx, |this, cx| {
                                this.start = start;
                                cx.notify();
                            })
                            .ok();
                    },
                    palette,
                )
            },
            None,
            palette,
        )
        .into_any_element()
    }

    fn render_clock_side(&self, palette: &Palette) -> AnyElement {
        h_flex()
            .gap(space::M)
            .child(
                widgets::field(
                    text::computer::CLOCK.as_str(),
                    Select::new(&self.clock).accessibility_label(text::computer::CLOCK),
                    None,
                    palette,
                )
                .flex_1(),
            )
            .child(
                widgets::field(
                    text::computer::YOU_PLAY.as_str(),
                    Select::new(&self.color).accessibility_label(text::computer::YOU_PLAY),
                    None,
                    palette,
                )
                .flex_1(),
            )
            .into_any_element()
    }
}

fn start_of(variant: Variant, fen: &str) -> Start {
    if variant == Variant::Chess960 {
        Start::Chess960
    } else if variant != Variant::Standard {
        Start::Variant
    } else if fen == INITIAL_FEN {
        Start::Standard
    } else {
        Start::Fen
    }
}

fn clock_select(
    clock: Option<Clock>,
    window: &mut Window,
    cx: &mut Context<GameOptions>,
) -> Choices {
    let clock_text = clock.map(|clock| format!("{}+{}", clock.minutes, clock.increment));
    let clock_row = crate::game::CLOCKS
        .iter()
        .position(|(label, _)| Some(*label) == clock_text.as_deref())
        .unwrap_or(0);
    new_game::clock_select(clock_row, window, cx)
}

fn opponent_select(
    current: &Opponent,
    window: &mut Window,
    cx: &mut Context<GameOptions>,
) -> (Vec<Sparring>, Choices) {
    let (opponents, opponent_labels) = opponents(cx);
    let opponent_row = match current {
        Opponent::Engine => None,
        Opponent::People(band) => human::BANDS
            .iter()
            .position(|one| one == band)
            .map(|row| row + 1),
        Opponent::Player(sparring) => opponents
            .iter()
            .position(|one| one == sparring)
            .map(|row| row + 1 + human::BANDS.len()),
    }
    .unwrap_or(0);
    let opponent = cx.new(|cx| {
        SelectState::new(
            opponent_labels,
            Some(IndexPath::new(opponent_row)),
            window,
            cx,
        )
    });
    (opponents, opponent)
}

fn subscribe(
    opponent: &Choices,
    number: &Entity<InputState>,
    variant_select: &Choices,
    variant_fen: &Entity<InputState>,
    window: &mut Window,
    cx: &mut Context<GameOptions>,
) -> Vec<Subscription> {
    vec![
        cx.subscribe_in(
            opponent,
            window,
            |this, _, event: &SelectEvent<Vec<SharedString>>, window, cx| {
                if matches!(event, SelectEvent::Confirm(Some(_))) {
                    this.match_rating(window, cx);
                    cx.notify();
                }
            },
        ),
        cx.subscribe(number, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.refresh_preview(cx);
            }
        }),
        cx.subscribe_in(
            variant_select,
            window,
            |this, _, _: &SelectEvent<Vec<SharedString>>, window, cx| {
                let label = variant_placeholder(this.chosen_variant(cx));
                let old_variant_position = match (this.chosen_variant(cx), this.variant_fen(cx)) {
                    (Some(variant), Some(fen)) => {
                        kchess_domain::rules::setup_start(variant, &fen).is_none()
                    }
                    _ => false,
                };
                this.variant_fen.update(cx, |input, cx| {
                    input.set_placeholder(label, window, cx);
                    if old_variant_position {
                        input.set_value("", window, cx);
                    }
                });
                cx.notify()
            },
        ),
        cx.subscribe(variant_fen, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        }),
    ]
}

fn opponents(cx: &App) -> (Vec<Sparring>, Vec<SharedString>) {
    let mut labels = vec![text::computer::STOCKFISH.text()];
    labels.extend(
        human::BANDS
            .iter()
            .map(|band| SharedString::from(human::name(*band))),
    );
    let opponents = cx
        .global::<GameDbHandle>()
        .0
        .read(cx)
        .databases(cx)
        .iter()
        .filter(|info| info.source == DatabaseSource::Player)
        .filter_map(|info| {
            let player = info.player.as_ref()?;
            labels.push(info.name.clone().into());
            Some(Sparring {
                database: info.id.clone(),
                player: player.username.clone(),
            })
        })
        .collect();
    (opponents, labels)
}

fn preview_state(fen: &str) -> BoardState {
    BoardState::preview(
        fen,
        kchess_domain::variant::Variant::Chess960,
        shakmaty::Color::White,
        None,
    )
}

impl Render for GameOptions {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let fen_problem = self.fen_problem(cx);
        let number_problem = self.number_problem(cx);
        let blocked = fen_problem.is_some() || number_problem.is_some();
        let people =
            self.start == Start::Standard && matches!(self.opponent(cx), Opponent::People(_));
        let hint = self
            .chosen_variant(cx)
            .map(|variant| text::variant_hint(variant).as_str().to_string());
        v_flex()
            .gap(space::L)
            .child(self.render_start(self.start, &palette, cx))
            .when(self.start == Start::Chess960, |form| {
                form.child(new_game::chess960_field(
                    &self.number,
                    number_problem.clone(),
                    cx.listener(|this, _, window, cx| this.randomize(window, cx)),
                    &palette,
                ))
                .child(
                    h_flex()
                        .justify_center()
                        .child(div().w(px(180.)).child(crate::board::cached(&self.preview))),
                )
            })
            .when(self.start == Start::Variant, |form| {
                form.child(new_game::variant_field(&self.variant, hint, &palette))
                    .child(new_game::start_fen_field(
                        &self.variant_fen,
                        fen_problem.clone(),
                        &palette,
                    ))
            })
            .when(self.start == Start::Fen, |form| {
                form.child(widgets::field(
                    "FEN",
                    Input::new(&self.fen).aria_label("FEN"),
                    fen_problem.clone(),
                    &palette,
                ))
            })
            .child(self.render_clock_side(&palette))
            .when(self.start == Start::Standard, |form| {
                form.child(widgets::field(
                    text::computer::OPPONENT.as_str(),
                    Select::new(&self.opponent).accessibility_label(text::computer::OPPONENT),
                    None,
                    &palette,
                ))
            })
            .when(!people, |form| {
                form.child(widgets::field(
                    text::computer::STOCKFISH_STRENGTH.as_str(),
                    Select::new(&self.level)
                        .accessibility_label(text::computer::STOCKFISH_STRENGTH),
                    None,
                    &palette,
                ))
            })
            .child(new_game::actions(
                "cancel-options",
                ("start-game", text::computer::START_GAME.as_str()),
                blocked,
                cx.listener(|this, _, window, cx| this.begin(window, cx)),
            ))
    }
}

pub(crate) fn open(options: Entity<GameOptions>, window: &mut Window, cx: &mut App) {
    crate::widgets::open_dialog(window, cx, move |dialog, _, _| {
        dialog
            .title(text::computer::NEW_GAME_AGAINST_STOCKFISH)
            .w(DialogSize::Medium)
            .child(options.clone())
    });
}
