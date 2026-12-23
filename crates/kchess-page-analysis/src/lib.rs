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

use kchess_contracts::said::Said;
use kchess_contracts::types::AnalysisTool as Tool;
use kchess_hack as _;
use kchess_ui::relabel::Placeholder as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

use kchess_ui::{name_dialog, theme};
use kchess_ui_app::{
    accounts, core, lichess_engines, loading, log, prefs, quit, reviews, setting_notice, settings,
    studies, timer,
};
use kchess_ui_board::{
    ai, board, engine_view, export, game, notation, position_engine, sound, voice, widgets,
};
use kchess_ui_data::game_db;
use kchess_ui_nav::{part, play_layout};

mod computer_practice;
mod deep_analysis;
mod document;
mod edits;
mod engine;
mod follow;
mod human;
mod import;
mod input;
mod load;
mod moves;
mod notes;
mod novelty;
mod opening_report;
mod page;
mod position;
mod practice;
mod questions;
mod review;
mod second_engine;
mod session;
mod similar_games;
mod study;
mod study_bar;
mod tree_view;
mod view;

#[cfg(feature = "test-support")]
pub use study_bar::save_game;

use crate::game::surface::TakesKeys as _;
use crate::game::tree::TreePgn as _;
use engine::prefs_lines;
use kchess_contracts::calls;
use kchess_contracts::types::AnalysisUpdate;
use kchess_ui_nav::page::PageKey;
use tree_view::TreeView;

#[derive(Clone, Copy)]
pub enum AnalysisKey {
    Engine,
    Threat,
    Best,
    Comment,
    Explorer,
    Delete,
    NextError,
    Glyph,
}

pub const KEYS: &[PageKey<AnalysisKey>] = &[
    PageKey {
        action: AnalysisKey::Engine,
        keys: &["l"],
        shown: text::Message::verbatim("L"),
        does: text::analysis::ENGINE_ON_OR_OFF,
    },
    PageKey {
        action: AnalysisKey::Threat,
        keys: &["x"],
        shown: text::Message::verbatim("X"),
        does: text::analysis::SHOW_THREAT,
    },
    PageKey {
        action: AnalysisKey::Best,
        keys: &["space"],
        shown: text::analysis::SPACE,
        does: text::analysis::PLAY_THE_BEST_MOVE,
    },
    PageKey {
        action: AnalysisKey::Comment,
        keys: &["c"],
        shown: text::Message::verbatim("C"),
        does: text::analysis::COMMENT,
    },
    PageKey {
        action: AnalysisKey::Explorer,
        keys: &["e"],
        shown: text::Message::verbatim("E"),
        does: text::analysis::EXPLORER,
    },
    PageKey {
        action: AnalysisKey::Delete,
        keys: &["delete", "backspace"],
        shown: text::analysis::DELETE,
        does: text::analysis::DELETE_FROM_THE_MOVE_SHOWN,
    },
    PageKey {
        action: AnalysisKey::NextError,
        keys: &["n"],
        shown: text::Message::verbatim("N"),
        does: text::analysis::NEXT_INACCURACY_MISTAKE_OR_BLUNDER_IN,
    },
    PageKey {
        action: AnalysisKey::Glyph,
        keys: &["1", "2", "3", "4", "5", "6"],
        shown: text::Message::verbatim("1 … 6"),
        does: text::analysis::MARK_THE_MOVE_SHOWN_AGAIN_UNMARK,
    },
];

pub use load::{init, new_board, open_linked, open_study, open_synced, replace};
pub use review::Opening;

use crate::voice::moves::{Access, BoardBar, VoiceMoves, board_bar};
use std::future::Future;
use std::time::Duration;

use futures::FutureExt as _;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Redo, Textarea, TextareaState, Undo};
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, IndexPath, Sizable as _, WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::{CoreError, Level};
use kchess_games::analysis::{AnalysisEngine, CloudLookup};
use kchess_ui::direction::h_flex;
use shakmaty::{Color, Square};

use crate::board::{Badge, BoardState, ChessBoard};
use crate::core::AppCore;
use crate::engine_view::EVAL_BAR;
use crate::export::Exporter;
use crate::game::STANDARD_FEN;
use crate::game::session::{Resumes, SessionSaver};
use crate::game::surface::Steps;
use crate::game::tree::{
    TreeNode, child_path, comment_text, format_eval, move_glyph, move_number, moves_of, path_of,
    pv_san,
};
use crate::game::view::Way;
use crate::game_db::GameDbHandle;
use crate::part::Part;
use crate::play_layout::{PANEL_MAX, PANEL_MIN, PlayLayout, panel_style};
use crate::settings::SettingsHandle;
use crate::studies::StudyHandle;
use crate::study_bar::{STUDY_BAR, StudyBar};
use crate::theme::{Palette, radii, tint};
use crate::widgets::KeyboardFocus as _;
use crate::widgets::Pressable as _;
use kchess_contracts::types::{AnalysisSession, SessionDocument, SessionKind, Sessions};
use kchess_domain::variant::{Setup, Variant};
use kchess_ui::icon;
use kchess_ui_board::live_game::{Pause, check_again_button};
use kchess_ui_explorer::PositionExplorer;
use position::{game_over, now_square, position_of};

const STALE_COPY: kchess_ui::text::Message = text::analysis::THIS_STUDY_WAS_CHANGED_IN_ANOTHER;
const CONFLICT: kchess_ui::text::Message = text::analysis::RECOVERED_SESSION_DIFFERS_FROM_THE_SAVED;

type StudySave = futures::future::Shared<
    std::pin::Pin<
        Box<dyn Future<Output = Result<kchess_contracts::types::StudyCommandResult, CoreError>>>,
    >,
>;

const EVALUATIONS_KEPT: usize = 600;
const CLOUD_DELAY: Duration = Duration::from_millis(300);
const EVAL_GAP: Pixels = px(8.);
const MATERIAL_ROW: Pixels = px(18.);

fn shown_tool(cx: &App) -> Tool {
    crate::prefs::get(cx).analysis_tool.unwrap_or(Tool::Moves)
}

type LinesChoice = SelectState<Vec<SharedString>>;

fn lines_select(lines: usize, window: &mut Window, cx: &mut Context<LinesChoice>) -> LinesChoice {
    kchess_ui::relabel::select(
        |_| {
            (1..=5)
                .map(|count| {
                    SharedString::from(text::lines_count(text::Count::of(f64::from(count))))
                })
                .collect()
        },
        Some(IndexPath::new(lines - 1)),
        window,
        cx,
    )
}

fn paused_note(pause: Pause, palette: &Palette) -> AnyElement {
    v_flex()
        .flex_1()
        .items_center()
        .gap(space::XS)
        .px(space::S)
        .py(space::XXL)
        .text_size(font::BODY)
        .text_center()
        .text_color(palette.text_muted)
        .child(pause.text())
        .when(pause == Pause::Unverified, |note| {
            note.child(check_again_button("assistance-check-again"))
        })
        .into_any_element()
}

pub struct AnalysisPage {
    root: TreeNode,
    path: String,
    edits: edits::Edits,
    typing_comment: Option<String>,
    threat: bool,
    orientation: Color,
    study: String,
    chapter: String,
    study_pgn: String,
    study_error: Option<Said>,
    study_save: kchess_ui_app::timer::Debounce,
    study_writing: Option<(u64, StudySave)>,
    study_writes: u64,
    navigation: u64,
    study_bar: Entity<StudyBar>,
    review: review::ReviewState,
    explainer: Entity<crate::ai::Explainer>,
    practice: Option<practice::Practice>,
    computer: Option<computer_practice::ComputerPractice>,
    quiz: Option<questions::Quiz>,
    deep: Option<deep_analysis::Deep>,
    deep_engine: crate::position_engine::PositionEngine,
    paused_for_review: bool,
    assisted: bool,
    notes: notes::Notes,
    moves_scroll: ScrollHandle,
    reveal_move: std::rc::Rc<std::cell::Cell<bool>>,
    explorer: Entity<PositionExplorer>,
    explorer_open: bool,
    panel: Entity<Part<AnalysisPage>>,
    exporter: Entity<Exporter>,
    board: Entity<ChessBoard>,
    layout: PlayLayout,
    move_box: crate::game::surface::MoveBox,
    lines_choice: Entity<SelectState<Vec<SharedString>>>,
    import: Entity<TextareaState>,
    import_error: Option<Said>,
    importing: Option<u64>,
    import_turn: u64,
    attached: bool,
    engine: AnalysisEngine,
    search: crate::position_engine::PositionEngine,
    cloud: CloudLookup,
    cloud_task: Option<Task<()>>,
    novelty: novelty::Novelty,
    human_play: human::HumanPlay,
    saver: SessionSaver<AnalysisPage>,
    wheel: crate::game::view::Wheel,
    focus: FocusHandle,
    voice: VoiceMoves,
    tried_labels: Vec<Subscription>,
    tried_done: Vec<String>,
    quiet_moves: bool,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for AnalysisPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Steps for AnalysisPage {
    fn steps(&self, _: &App) -> Option<(usize, usize)> {
        None
    }

    fn step_to(&mut self, _: usize, _: &mut Window, _: &mut Context<Self>) {}

    fn wheel(&mut self) -> &mut crate::game::view::Wheel {
        &mut self.wheel
    }

    fn step_by(&mut self, way: Way, _: &mut Window, cx: &mut Context<Self>) {
        match way {
            Way::On => self.forward(cx),
            Way::Back => self.back(cx),
        }
    }
}

impl Resumes for AnalysisPage {
    fn saver(&mut self) -> &mut SessionSaver<Self> {
        &mut self.saver
    }

    fn snapshot(&mut self, _: &mut Context<Self>) -> SessionDocument {
        SessionDocument::Analysis(AnalysisSession {
            pgn: self.root.pgn_text(),
            path: self.path.clone(),
            orientation: self.orientation,
            study: self.study.clone(),
            chapter: self.chapter.clone(),
        })
    }

    fn resume(&mut self, saved: Option<Sessions>, _: &mut Window, cx: &mut Context<Self>) {
        let Some(mut saved) = saved else {
            return;
        };
        let session = saved.analysis.take();
        if let Some(session) = session.filter(|_| self.navigation == 0) {
            self.reopen(&session, cx);
            self.follow_game(cx);
        } else if self.navigation > 0 || !self.root.children.is_empty() {
            self.schedule_save(cx);
        }
    }
}

impl AnalysisPage {
    fn observe_prefs(cx: &mut Context<Self>) {
        crate::prefs::observe(cx, |prefs| {
            (
                prefs.analysis_engine,
                prefs.analysis_lines,
                prefs.analysis_infinite,
                prefs.analysis_arrows,
                prefs.analysis_tool,
                prefs.analysis_lichess_engine.clone(),
                prefs.analysis_beside,
            )
        });
    }

    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> AnalysisPage {
        let (root, path, orientation) = (TreeNode::new(None), String::new(), Color::White);
        let page = cx.weak_entity();
        let study_bar = cx.new(|cx| StudyBar::new(page, window, cx));
        let board = cx.new(|_| {
            ChessBoard::new(BoardState::of(
                &position_of(Variant::Standard, STANDARD_FEN).unwrap_or_default(),
                orientation,
                None,
                None,
            ))
        });
        let (move_box, typed) = crate::game::surface::MoveBox::new(Self::typed_move, window, cx);
        let lines = prefs_lines(cx);
        let lines_choice = cx.new(|cx| lines_select(lines, window, cx));
        let import = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(8)
                .placeholder("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1")
        });
        let notes_field = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(2)
                .placeholder_in_language(text::analysis::WHATS_THE_IDEA_HERE, window, cx)
        });
        let explorer =
            cx.new(|cx| PositionExplorer::new(kchess_ui_explorer::Layout::List, window, cx));
        let subscriptions = Self::subscribe(
            (&explorer, &notes_field, &board, &lines_choice),
            typed,
            window,
            cx,
        );
        Self::observe_prefs(cx);
        let edits = edits::Edits::new(&root, &path);
        let mut page = AnalysisPage {
            root,
            path,
            edits,
            typing_comment: None,
            threat: false,
            orientation,
            study: String::new(),
            chapter: String::new(),
            study_pgn: String::new(),
            study_error: None,
            study_save: Default::default(),
            study_writing: None,
            study_writes: 0,
            navigation: 0,
            study_bar,
            review: review::ReviewState::new(Vec::new()),
            explainer: cx.new(|_| crate::ai::Explainer::default()),
            practice: None,
            computer: None,
            quiz: None,
            deep: None,
            deep_engine: Default::default(),
            paused_for_review: false,
            assisted: Self::assistance_allowed(cx),
            notes: notes::Notes {
                field: notes_field,
                editing: false,
                filled_for: None,
            },
            moves_scroll: ScrollHandle::new(),
            reveal_move: std::rc::Rc::new(std::cell::Cell::new(true)),
            explorer,
            explorer_open: false,
            panel: Part::panel(|this, window, cx| this.render_panel(window, cx), cx),
            exporter: cx.new(|_| Exporter::default()),
            board,
            layout: PlayLayout::new(cx),
            move_box,
            lines_choice,
            import,
            import_error: None,
            importing: None,
            import_turn: 0,
            attached: false,
            engine: AnalysisEngine::new(EVALUATIONS_KEPT),
            search: Default::default(),
            cloud: CloudLookup::default(),
            cloud_task: None,
            novelty: Default::default(),
            human_play: Default::default(),
            saver: SessionSaver::start(SessionKind::Analysis, &[], window, cx),
            wheel: Default::default(),
            focus: cx.focus_handle(),
            voice: VoiceMoves::new(crate::voice::VoiceSource::Analysis, cx),
            tried_labels: Vec::new(),
            tried_done: Vec::new(),
            quiet_moves: false,
            _subscriptions: subscriptions,
        };
        page.redraw(cx);
        page.read_mistakes(cx);
        Self::persist_on_quit(cx);
        page
    }

    fn node(&self) -> &TreeNode {
        self.root.node_at(&self.path)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn answer_drill(
        &mut self,
        item: &kchess_contracts::types::Drill,
        clean: bool,
        cx: &mut Context<Self>,
    ) {
        self.answer_mistake(item, clean, cx);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn drills(&self) -> &[kchess_contracts::types::Drill] {
        &self.review.mistakes
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn shown_fen(&self) -> String {
        self.node().fen.clone()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn finished_review(
        &self,
        cx: &App,
    ) -> Option<(
        kchess_contracts::types::StoredReview,
        kchess_domain::review::GameAnalysis,
    )> {
        let review = self
            .review(cx)
            .filter(|review| review.complete && review.key == self.mainline_key())?;
        let (analysis, _) = &*self.game_analysis(cx)?;
        Some(((*review).clone(), analysis.clone()))
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn autosave_for_test(&mut self, cx: &mut Context<Self>) {
        self.persist_study(cx);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn play_for_test(&mut self, uci: &str, cx: &mut Context<Self>) -> bool {
        self.play(uci, cx)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn hear_for_test(&mut self, text: &str, cx: &mut Context<Self>) {
        let heard = self.voice.control.hear_clearly(text);
        self.voice_heard(&heard, cx);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn orientation_for_test(&self) -> Color {
        self.orientation
    }
}

#[cfg(test)]
mod tests;
