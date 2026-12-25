use super::{AnalysisPage, edits};
use crate::game::played::{DatabaseGame, PlayedGame};
use crate::game::tree::TreePgn as _;
use crate::game::tree::moves_of;
use crate::study_bar::StudyBar;
use crate::widgets;
use gpui_kit::*;
use kchess_contracts::said::Said;
use kchess_domain::result::GameResult;
use kchess_domain::variant::Setup;
use kchess_ui::notice::Notice;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::text;
use shakmaty::Color;

impl AnalysisPage {
    #[doc(hidden)]
    pub fn pgn(&self) -> String {
        self.root.pgn_text()
    }

    #[doc(hidden)]
    pub fn study_bar(&self) -> Entity<StudyBar> {
        self.study_bar.clone()
    }

    #[doc(hidden)]
    pub fn study_id(&self) -> &str {
        &self.study
    }

    #[doc(hidden)]
    pub fn chapter_id(&self) -> &str {
        &self.chapter
    }

    pub(crate) fn unsaved_study_edits(&self) -> bool {
        !self.study.is_empty() && self.root.pgn_text() != self.study_pgn
    }

    pub(crate) fn study_failure(&self) -> Option<Said> {
        self.study_error.clone()
    }

    pub(crate) fn study_error(&self) -> Option<String> {
        self.study_error.as_ref().map(text::said)
    }

    #[doc(hidden)]
    pub fn header(&self, key: &str) -> String {
        self.root
            .header(key)
            .filter(|value| *value != "?")
            .unwrap_or_default()
            .to_string()
    }

    #[doc(hidden)]
    pub fn set_header(&mut self, key: &str, value: &str, cx: &mut Context<Self>) {
        self.root.set_header(key, value);
        self.changed(cx);
    }

    pub(crate) fn players(&self) -> Option<String> {
        let (white, black) = (
            self.header(kchess_domain::pgn::tag::WHITE),
            self.header(kchess_domain::pgn::tag::BLACK),
        );
        (!white.is_empty() && !black.is_empty()).then(|| format!("{white} – {black}"))
    }

    #[doc(hidden)]
    pub fn database_game(&self) -> Option<&DatabaseGame> {
        self.review.origin.as_ref()?.database.as_ref()
    }

    pub(crate) fn saved_to_database(
        &mut self,
        game: DatabaseGame,
        navigation: u64,
        cx: &mut Context<Self>,
    ) {
        if self.navigation != navigation {
            return;
        }
        self.review
            .origin
            .get_or_insert_with(Default::default)
            .database = Some(game);
        self.find_novelty(cx);
        cx.notify();
    }

    pub(crate) fn navigation(&self) -> u64 {
        self.navigation
    }

    pub(crate) fn unsaved(&self) -> bool {
        self.study.is_empty() && !self.root.children.is_empty()
    }

    pub(super) fn game_export(&self) -> PlayedGame {
        let mainline = self.mainline();
        let depth = if self.path.is_empty() {
            0
        } else {
            self.path.split(' ').count()
        };
        PlayedGame {
            setup: if self.standard_rules() {
                crate::game::setup_from_fen(&self.root.fen)
            } else {
                Setup {
                    variant: self.root.variant(),
                    fen: self.root.fen.clone(),
                }
            },
            ply: Some(depth.min(mainline.len())),
            moves: mainline,
            orientation: self.orientation,
            white: self.player_name(Color::White),
            black: self.player_name(Color::Black),
            result: GameResult::from_key(&self.header(kchess_domain::pgn::tag::RESULT))
                .and_then(GameResult::outcome),
            player: self.review.origin.as_ref().and_then(|origin| origin.player),
            account: self
                .review
                .origin
                .as_ref()
                .and_then(|origin| origin.account.clone()),
            lichess_id: self
                .review
                .origin
                .as_ref()
                .and_then(|origin| origin.game_id.clone())
                .filter(|id| !kchess_domain::chesscom::is_game_id(id)),
            pgn: None,
            shown: Some(moves_of(&self.path)),
        }
    }

    pub(crate) fn copy_fen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let fen = self.node().fen.clone();
        self.copy(fen, "FEN", window, cx);
    }

    pub(crate) fn copy_pgn(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pgn = self.root.pgn_text();
        self.copy(pgn, "PGN", window, cx);
    }

    pub(crate) fn copy_shown_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = self.path.clone();
        self.copy_line(&path, window, cx);
    }

    pub(super) fn copy_line(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let pgn = self.root.line_to(path).pgn_text();
        self.copy(pgn, text::analysis::LINE.as_str(), window, cx);
    }

    pub(super) fn copy(
        &self,
        text: String,
        what: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        window.push_notice(SharedString::from(text::analysis::copied(what)), cx);
    }

    pub(super) fn delete_from_here(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.path.clone();
        if at.is_empty() {
            return;
        }
        self.remove(&at, cx);
        let page = cx.entity().downgrade();
        window.push_notice(
            widgets::action_notification(
                Notice::new().title(text::analysis::MOVES_DELETED),
                "undo-delete-moves",
                text::analysis::UNDO.as_str(),
                move |window, cx| {
                    page.update(cx, |page, cx| page.undo(window, cx)).ok();
                },
            ),
            cx,
        );
    }

    pub(crate) fn undo(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(snapshot) = self.edits.undo() {
            self.restore(snapshot, cx);
        }
    }

    pub(crate) fn redo(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(snapshot) = self.edits.redo() {
            self.restore(snapshot, cx);
        }
    }

    pub(crate) fn can_undo(&self) -> bool {
        self.edits.can_undo()
    }

    pub(crate) fn can_redo(&self) -> bool {
        self.edits.can_redo()
    }

    fn restore(&mut self, snapshot: edits::Snapshot, cx: &mut Context<Self>) {
        self.root = snapshot.root;
        self.path = self.root.existing_path(&snapshot.path);
        self.refill_comment_field();
        self.changed(cx);
        cx.notify();
    }

    fn refill_comment_field(&mut self) {
        self.notes.filled_for = None;
    }
}
