mod draw;
mod judging;

use kchess_contracts::calls;
use kchess_contracts::types::{AnalysisRequestFields, AnalysisUpdate, EngineLine};
use kchess_ui::relabel::Placeholder as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::{Disableable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_domain::training::guess::{self, Eval, Evals, Flaw, Grade, Judged};
use kchess_domain::variant::{Setup, Variant};
use kchess_ui::direction::h_flex;
use shakmaty::{Color, Position as _};

use super::guess_find::{Found, GameFinder};
use super::run;
use crate::board::{Arrow, BoardEvent, ChessBoard};
use crate::core::{AppCore, ClientEvent, CoreEvent};
use crate::game::tree::TreeNode;
use crate::game::view;
use crate::live_game::LiveGameHandle;
use crate::position_engine::{EngineLook, PositionEngine};
use crate::theme::Palette;
use crate::voice::moves::{Access, Action, BoardBar, Turn, VoiceMoves, board_bar};
use crate::widgets::{self, Pill, Tone};
use kchess_ui::icon;
use kchess_ui_nav::play_layout::{PANEL_MAX, PANEL_MIN, PlayLayout, side_padding, tab_bar_height};

const REPLY_DELAY: Duration = Duration::from_millis(450);
const PROBE_DEPTH: f64 = 14.;
const PROBE_TIME: Duration = Duration::from_millis(2000);
const BEST_LINES: u32 = 3;

#[derive(Clone)]
struct Game {
    setup: Setup,
    moves: Vec<String>,
    sans: Vec<String>,
    white: String,
    black: String,
    year: Option<String>,
}

impl Game {
    fn from_pgn(pgn: &str) -> Result<Game, text::Message> {
        if crate::game::pgn_variant(pgn) != Some(Variant::Standard) {
            return Err(text::practice::ONLY_STANDARD_CHESS_GAMES_CAN_BE);
        }
        let root = TreeNode::from_pgn(pgn).ok_or(text::practice::THAT_PGN_COULD_NOT_BE_READ)?;
        let mut moves = Vec::new();
        let mut node = &root;
        while let Some(next) = node.children.first() {
            moves.push(next.uci.clone());
            node = next;
        }
        if moves.is_empty() {
            return Err(text::practice::THAT_GAME_HAS_NO_MOVES);
        }
        let setup = Setup::standard_at(root.fen.clone());
        let sans = view::sans(&setup, &moves);
        if sans.len() != moves.len() {
            return Err(text::practice::THAT_PGN_COULD_NOT_BE_READ);
        }
        let header = |key: &str| {
            root.header(key)
                .filter(|name| !name.is_empty() && *name != "?")
                .unwrap_or("?")
                .to_string()
        };
        let year = header(kchess_domain::pgn::tag::DATE)
            .get(..4)
            .filter(|year| year.chars().all(|digit| digit.is_ascii_digit()))
            .map(str::to_string);
        Ok(Game {
            setup,
            moves,
            sans,
            white: header(kchess_domain::pgn::tag::WHITE),
            black: header(kchess_domain::pgn::tag::BLACK),
            year,
        })
    }

    fn turn_at(&self, ply: usize) -> Color {
        view::turn(view::position_at(&self.setup, &self.moves, ply).as_ref())
    }
}

struct Guessed {
    ply: usize,
    san: String,
    played: String,
    best_san: Option<String>,
    judged: Judged,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Probe {
    Best(usize),
    Played(usize),
    Guess,
}

fn eval_of(line: &EngineLine, side: Color) -> Option<Eval> {
    let eval = if let Some(mate) = line.mate {
        Eval::Mate(mate as i32)
    } else {
        Eval::Cp(line.cp? as i32)
    };
    Some(eval.for_side(side == Color::White))
}

fn grade_text(grade: Grade) -> kchess_ui::text::Message {
    match grade {
        Grade::Master | Grade::Played => text::practice::THE_MOVE_PLAYED,
        Grade::Better => text::practice::BETTER_THAN_THE_MOVE_PLAYED,
        Grade::Best => text::practice::AS_GOOD_AS_THE_BEST_MOVE,
        Grade::Good => text::practice::A_GOOD_MOVE,
        Grade::Fair => text::practice::PLAYABLE,
        Grade::Miss => text::practice::NOT_CLOSE,
    }
}

fn points_text(points: u32) -> String {
    text::practice::points_count(text::Count::of(f64::from(points)))
}

pub struct GuessMoves {
    game: Option<Game>,
    side: Color,
    ply: usize,
    viewing: Option<usize>,
    guesses: Vec<Guessed>,
    pending: Option<String>,
    probe: Option<Probe>,
    best: Option<(usize, Vec<EngineLine>)>,
    played_eval: Option<(usize, Option<Eval>)>,
    engine: PositionEngine,
    engine_ready: Option<bool>,
    error: Option<kchess_contracts::said::Said>,
    board: Entity<ChessBoard>,
    layout: PlayLayout,
    move_box: crate::game::surface::MoveBox,
    voice: VoiceMoves,
    pgn: Entity<TextareaState>,
    finder: Entity<GameFinder>,
    look: EngineLook,
    reply: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

fn engine_of(view: &mut GuessMoves) -> &mut PositionEngine {
    &mut view.engine
}

impl GuessMoves {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> GuessMoves {
        let board = cx.new(|_| {
            ChessBoard::new(view::board_state(
                &Setup::standard(),
                &[],
                0,
                Color::White,
                None,
            ))
        });
        let (move_box, typed) = crate::game::surface::MoveBox::new(Self::typed_move, window, cx);
        let pgn = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(6)
                .placeholder_in_language(text::practice::N1_E4_E5_2_NF3_NC6, window, cx)
        });
        let finder = cx.new(|cx| GameFinder::new(window, cx));
        let events = cx.global::<AppCore>().events.clone();
        let subscriptions = vec![
            cx.subscribe(&finder, |this, _, found: &Found, cx| match found {
                Found::Game { pgn, side } => {
                    this.load(pgn, Some(*side), cx);
                }
            }),
            cx.subscribe(&board, |this, _, event: &BoardEvent, cx| {
                if let BoardEvent::Move(uci) = event {
                    this.guess(uci.clone(), cx);
                }
            }),
            typed,
            cx.subscribe(
                &crate::voice::handle(cx),
                |this, _, event: &crate::voice::VoiceEvent, cx| this.voice_heard(event, cx),
            ),
            cx.observe(&crate::voice::handle(cx), |_, _, cx| cx.notify()),
            cx.subscribe(&events, |this, _, event: &ClientEvent, cx| {
                if let ClientEvent::Event(CoreEvent::Analysis(update)) = event {
                    this.engine_update(update, cx);
                }
            }),
        ];
        let side = crate::prefs::get(cx)
            .guess_side
            .map_or(Color::White, Color::from);
        let status = cx
            .global::<AppCore>()
            .request(calls::EngineStatus { variant: None });
        cx.spawn(async move |this, cx| {
            let ready = matches!(status.await, Ok(status) if status.ready);
            this.update(cx, |this, cx| this.engine_known(ready, cx))
                .ok();
        })
        .detach();
        GuessMoves {
            game: None,
            side,
            ply: 0,
            viewing: None,
            guesses: Vec::new(),
            pending: None,
            probe: None,
            best: None,
            played_eval: None,
            engine: PositionEngine::default(),
            engine_ready: None,
            error: None,
            board,
            layout: PlayLayout::under(tab_bar_height::<crate::Tab, _>, cx),
            move_box,
            voice: VoiceMoves::new(crate::voice::VoiceSource::Guess, cx),
            pgn,
            finder,
            look: EngineLook::default(),
            reply: None,
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn load(&mut self, pgn: &str, side: Option<Color>, cx: &mut Context<Self>) -> bool {
        match Game::from_pgn(pgn) {
            Ok(game) => {
                if let Some(side) = side {
                    self.set_side(side, cx);
                }
                self.error = None;
                self.game = Some(game);
                self.restart(cx);
                true
            }
            Err(problem) => {
                self.error = Some(problem.into());
                cx.notify();
                false
            }
        }
    }

    fn set_side(&mut self, side: Color, cx: &mut Context<Self>) {
        self.side = side;
        crate::prefs::set(
            cx,
            crate::prefs::ViewPreference::GuessSide(Some(side.into())),
        );
    }

    fn restart(&mut self, cx: &mut Context<Self>) {
        self.stop_engine(cx);
        self.ply = 0;
        self.viewing = None;
        self.guesses.clear();
        self.pending = None;
        self.best = None;
        self.played_eval = None;
        self.reply = None;
        self.advance(cx);
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.stop_engine(cx);
        self.reply = None;
        self.game = None;
        self.guesses.clear();
        self.pending = None;
        cx.notify();
    }

    fn finished(&self) -> bool {
        self.game
            .as_ref()
            .is_some_and(|game| self.ply >= game.moves.len())
    }

    fn your_turn(&self) -> bool {
        self.pending.is_none()
            && self.game.as_ref().is_some_and(|game| {
                self.ply < game.moves.len() && game.turn_at(self.ply) == self.side
            })
    }

    fn engine_usable(&self, cx: &App) -> bool {
        self.engine_ready == Some(true)
            && cx
                .global::<LiveGameHandle>()
                .0
                .read(cx)
                .assistance_allowed()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn engine_status_known(&mut self, forget: bool) -> bool {
        if forget {
            self.engine_ready = None;
        }
        self.engine_ready.is_some()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn answer_engine_status(&mut self, ready: bool, cx: &mut Context<Self>) {
        self.engine_known(ready, cx);
    }

    fn engine_known(&mut self, ready: bool, cx: &mut Context<Self>) {
        self.engine_ready = Some(ready);
        if let Some(uci) = self.pending.clone() {
            if self.engine_usable(cx) {
                self.judge_pending(cx);
            } else {
                self.judged(&uci, Evals::default(), cx);
            }
        } else if self.your_turn() && self.probe.is_none() && self.engine_usable(cx) {
            self.start_probe(Probe::Best(self.ply), None, cx);
        }
        self.redraw(cx);
    }

    fn advance(&mut self, cx: &mut Context<Self>) {
        let Some(game) = &self.game else {
            return;
        };
        if self.ply >= game.moves.len() {
            self.stop_engine(cx);
        } else if game.turn_at(self.ply) != self.side {
            let first = self.ply == 0;
            self.reply = Some(cx.spawn(async move |this, cx| {
                if !first {
                    cx.background_executor().timer(REPLY_DELAY).await;
                }
                this.update(cx, |this, cx| this.other_move(cx)).ok();
            }));
        } else if self.engine_usable(cx) {
            self.start_probe(Probe::Best(self.ply), None, cx);
        }
        self.redraw(cx);
    }

    fn other_move(&mut self, cx: &mut Context<Self>) {
        let Some(san) = self.game.as_ref().and_then(|game| game.sans.get(self.ply)) else {
            return;
        };
        crate::sound::move_sound(&san.clone(), crate::sound::By::Opponent, cx);
        self.ply += 1;
        self.advance(cx);
    }

    fn typed_move(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(game) = &self.game else {
            return;
        };
        let position = view::position_at(&game.setup, &game.moves, self.ply);
        if let Some(uci) = self.move_box.take(position.as_ref(), window, cx) {
            self.guess(uci, cx);
        }
    }

    fn setup_now(&self) -> Setup {
        self.game
            .as_ref()
            .and_then(|game| view::position_at(&game.setup, &game.moves, self.ply))
            .map(|position| Setup {
                variant: Variant::Standard,
                fen: kchess_domain::rules::make_fen(&position),
            })
            .unwrap_or_else(|| Setup::standard_at(""))
    }

    fn sync_voice(&mut self, cx: &mut Context<Self>) {
        let (context, line) = match &self.game {
            Some(game) => (
                format!(
                    "{}:{}:{}:{}",
                    game.white,
                    game.black,
                    self.ply,
                    self.pending.is_some()
                ),
                Some(game.sans[..self.ply.min(game.sans.len())].to_vec()),
            ),
            None => (String::new(), None),
        };
        let listening = self.your_turn();
        self.voice.sync(
            &context,
            line,
            kchess_domain::voice::grammar(kchess_domain::voice::Grammar::Game).to_vec(),
            listening,
            cx,
        );
    }

    fn voice_heard(&mut self, event: &crate::voice::VoiceEvent, cx: &mut Context<Self>) {
        let setup = self.setup_now();
        let turn = Turn {
            taking: self.your_turn(),
            idle: Some(if self.finished() {
                text::practice::THE_GAME_IS_OVER.as_str()
            } else {
                text::practice::WAIT_FOR_YOUR_MOVE_TO_GUESS.as_str()
            }),
            immediate: false,
        };
        let Some(action) = self.voice.hear(event, &setup, turn, |_| None, cx) else {
            return;
        };
        if let Action::Play(uci) = action {
            self.guess(uci, cx);
        }
        cx.notify();
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn hear_for_test(&mut self, text: &str, cx: &mut Context<Self>) {
        let heard = self.voice.control.hear_clearly(text);
        self.voice_heard(&heard, cx);
    }

    fn canonical(&self, uci: &str) -> String {
        self.game
            .as_ref()
            .and_then(|game| view::position_at(&game.setup, &game.moves, self.ply))
            .and_then(|position| kchess_domain::position::canonical_uci(&position, uci))
            .unwrap_or_else(|| uci.to_string())
    }

    fn guess(&mut self, uci: String, cx: &mut Context<Self>) {
        let uci = self.canonical(&uci);
        if !self.your_turn() {
            return self.redraw(cx);
        }
        if self.engine_ready.is_none() {
            self.pending = Some(uci);
            return self.redraw(cx);
        }
        if !self.engine_usable(cx) {
            self.stop_engine(cx);
            return self.judged(&uci, Evals::default(), cx);
        }
        self.pending = Some(uci);
        self.judge_pending(cx);
        self.redraw(cx);
    }

    fn ended(game: &Game, history: &[String]) -> Option<Eval> {
        let after = view::position_at(&game.setup, history, history.len())?;
        if after.is_checkmate() {
            Some(Eval::Mate(1))
        } else if after.is_stalemate() || after.is_insufficient_material() {
            Some(Eval::Cp(0))
        } else {
            None
        }
    }

    fn view(&mut self, ply: usize, cx: &mut Context<Self>) {
        if self.finished() {
            self.viewing = Some(ply);
            self.redraw(cx);
        }
    }

    fn redraw(&mut self, cx: &mut Context<Self>) {
        self.sync_voice(cx);
        let Some(game) = &self.game else {
            return cx.notify();
        };
        let ply = self.viewing.unwrap_or(self.ply);
        let movable = self.your_turn().then_some(self.side);
        let mut state = view::board_state(&game.setup, &game.moves, ply, self.side, movable);
        if let Some(uci) = &self.pending
            && let Some((from, to)) = crate::board::last_squares(uci)
        {
            state.arrows = vec![Arrow::brush("blue", from, to)];
        }
        state.blindfold = crate::settings::frontend(cx).blindfold;
        self.board
            .update(cx, |board, cx| board.set_state(state, cx));
        cx.notify();
    }

    fn start_from_field(&mut self, cx: &mut Context<Self>) {
        let text = self.pgn.read(cx).value().trim().to_string();
        if !text.is_empty() {
            self.load(&text, None, cx);
        }
    }

    fn choose_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        kchess_ui_board::export::choose_game_file(
            window,
            cx,
            |this, text, window, cx| match text {
                Some(text) => {
                    this.pgn
                        .update(cx, |field, cx| field.set_value(text.clone(), window, cx));
                    this.load(&text, None, cx);
                }
                None => {
                    this.error = Some(text::practice::CHOOSE_A_PGN_FILE_UNDER_2.into());
                    cx.notify();
                }
            },
        );
    }
}

impl Render for GuessMoves {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        if self.game.is_some() {
            self.render_game(window, cx, &palette)
        } else {
            self.render_home(window, cx, &palette)
        }
    }
}

pub(crate) fn loaded(pgn: &str) -> Result<(Vec<String>, Setup), text::Message> {
    Game::from_pgn(pgn).map(|game| (game.moves, game.setup))
}

#[cfg(test)]
mod tests {
    use super::{EngineLine, Game, eval_of};

    use kchess_domain::training::guess::Eval;
    use shakmaty::Color;

    #[test]
    fn a_game_is_its_mainline() {
        let game =
            Game::from_pgn("[White \"Carlsen\"]\n[Black \"?\"]\n\n1. e4 e5 (1... c5) 2. Nf3 Nc6 *")
                .unwrap();
        assert_eq!(game.sans, ["e4", "e5", "Nf3", "Nc6"]);
        assert_eq!((game.white.as_str(), game.black.as_str()), ("Carlsen", "?"));
        assert_eq!(game.turn_at(1), Color::Black);
    }

    #[test]
    fn a_game_names_its_players_and_year_in_every_language() {
        use kchess_ui::text::{Language, use_language_on_this_thread};
        for language in Language::CHOOSABLE {
            use_language_on_this_thread(Some(language));
            let game = Game::from_pgn(
                "[White \"Ann\"]\n[Black \"Bob\"]\n[Date \"1999.01.02\"]\n\n1. e4 *",
            );
            use_language_on_this_thread(None);
            let game = game.unwrap();
            assert_eq!((game.white.as_str(), game.black.as_str()), ("Ann", "Bob"));
            assert_eq!(game.year.as_deref(), Some("1999"));
        }
    }

    #[test]
    fn only_standard_games_with_moves_are_guessed() {
        assert!(Game::from_pgn("[Variant \"Atomic\"]\n\n1. e4 *").is_err());
        assert!(Game::from_pgn("*").is_err());
    }

    #[test]
    fn lines_are_read_for_the_guessing_side() {
        let line = |cp, mate| EngineLine {
            rank: 1,
            depth: 10.,
            cp,
            mate,
            pv: vec!["e2e4".into()],
        };
        let ahead = line(Some(31.), None);
        assert_eq!(eval_of(&ahead, Color::White), Some(Eval::Cp(31)));
        assert_eq!(eval_of(&ahead, Color::Black), Some(Eval::Cp(-31)));
        let mate = line(None, Some(-2.));
        assert_eq!(eval_of(&mate, Color::Black), Some(Eval::Mate(2)));
    }

    #[gpui_kit::test]
    fn the_engine_judges_only_when_installed_and_allowed(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let mut app = kchess_ui_board::testing::Started::new(cx);
        app.wait_for_engine_help();
        let page = app.with_window(|window, cx| cx.new(|cx| super::GuessMoves::new(window, cx)));
        let usable =
            |app: &mut kchess_ui_board::testing::Started, ready: Option<bool>, allowed: bool| {
                app.with_window(|_, cx| {
                    kchess_ui_board::live_game::handle(cx).update(cx, |live, cx| {
                        live.set(
                            (!allowed).then_some(kchess_ui_board::live_game::Pause::LiveGame),
                            false,
                            cx,
                        )
                    });
                    page.update(cx, |page, cx| {
                        page.engine_ready = ready;
                        page.engine_usable(cx)
                    })
                })
            };
        assert!(usable(&mut app, Some(true), true));
        assert!(!usable(&mut app, Some(true), false), "a live game");
        assert!(!usable(&mut app, Some(false), true), "not installed");
        assert!(!usable(&mut app, None, true), "not known yet");
    }
}
