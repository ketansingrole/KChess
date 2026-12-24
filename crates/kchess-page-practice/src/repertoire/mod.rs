use crate::prefs::ViewPreference;
use kchess_contracts::types::{
    Keyed, RepertoireChapter, RepertoireMisses, RepertoireSchedule, RepertoireStudy, Study,
};
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use std::time::Duration;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_domain::training::repetition;
use shakmaty::Color;

use super::run;
use crate::board::{Arrow, BoardEvent, BoardState, ChessBoard};
use crate::game::tree::TreeNode;
use crate::settings::{SettingsChanged, SettingsHandle};
use crate::studies::StudyHandle;
use crate::theme::Palette;
use crate::voice::moves::VoiceMoves;
use crate::widgets::{self, Choice};
use draw::{color_pills, comment_note, feedback_banner, help_popover, panel_head};
use kchess_ui_board::game::OpeningChoice;
use kchess_ui_nav::play_layout::{PANEL_MAX, PANEL_MIN, PlayLayout, tab_bar_height};

pub(crate) mod at_a_rating;
mod check;
mod choices;
mod draw;
mod drill;
mod lines;
mod make;
mod misses;
pub(crate) mod your_games;
use lines::*;

type Sources = (bool, bool, Vec<(String, String)>);
const OWN_DATABASE: &str = "own";
const EXTRA_PLIES: usize = 6;
const LOOKUP_BUDGET: usize = 16;
const REPLY: Duration = Duration::from_millis(450);
const FIRST_REPLY: Duration = Duration::from_millis(400);
const NEXT_LINE: Duration = Duration::from_millis(1400);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Ok,
    Wrong,
    Done,
    Info,
}

struct Feedback {
    kind: Kind,
    text: String,
    detail: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RepertoireAction {
    ShowMove,
    Restart,
    Review,
    Forget,
    Save,
}

#[derive(Clone, PartialEq)]
struct Choices {
    edited: Option<serde_json::Number>,
    study: String,
    chapter: String,
    color: Color,
    opening: Option<OpeningChoice>,
}

fn player_names(players: &[(&str, &str, &str)]) -> Vec<(String, String)> {
    players
        .iter()
        .map(|&(id, username, name)| {
            let shared = players
                .iter()
                .filter(|(_, other, _)| other.eq_ignore_ascii_case(username))
                .count()
                > 1;
            (
                id.to_string(),
                if shared { name } else { username }.to_string(),
            )
        })
        .collect()
}

fn expected_text(expected: &[&str]) -> String {
    if expected.is_empty() {
        text::practice::EXPECTED_NOTHING_LINE_ENDED.to_string()
    } else {
        text::practice::expected(expected.join(text::practice::OR.as_str()))
    }
}

pub struct Repertoire {
    studies: Vec<Study>,
    misses: RepertoireMisses,
    schedule: RepertoireSchedule,
    misses_read: crate::loading::Epoch,
    target: Option<String>,
    line_missed: bool,
    reviewing: bool,
    drill: Option<TreeNode>,
    drill_for: Option<(Option<OpeningChoice>, Color)>,
    preparing: bool,
    note: String,
    drill_task: Option<Task<()>>,
    roots: Vec<TreeNode>,
    at: Option<(usize, String)>,
    feedback: Option<Feedback>,
    hint: Vec<Arrow>,
    lines: u32,
    correct: u32,
    wrong: u32,
    saving: bool,
    making: bool,
    sources: Sources,
    reply: Option<Task<()>>,
    board: Entity<ChessBoard>,
    layout: PlayLayout,
    move_box: crate::game::surface::MoveBox,
    voice: VoiceMoves,
    study_select: Entity<SelectState<Vec<Choice>>>,
    chapter_select: Entity<SelectState<Vec<Choice>>>,
    stale_selects: bool,
    built_for: Option<Choices>,
    _subscriptions: Vec<Subscription>,
}

impl Repertoire {
    #[cfg(any(test, feature = "test-support"))]
    pub fn drilled_opening(&self) -> Option<&str> {
        let (opening, _) = self.drill_for.as_ref()?;
        opening.as_ref().map(|opening| opening.name.as_str())
    }

    fn follow_app(cx: &mut Context<Self>) -> Vec<Subscription> {
        let settings = cx.global::<SettingsHandle>().0.clone();
        vec![
            cx.observe(&cx.global::<StudyHandle>().0.clone(), |this, _, cx| {
                this.studies = Self::studies_of(cx);
                this.refresh_selects_soon(cx);
                this.follow_choices(cx);
                cx.notify();
            }),
            cx.observe_global::<crate::prefs::Preferences>(|this, cx| this.follow_choices(cx)),
            cx.observe(
                &cx.global::<kchess_ui_data::game_db::GameDbHandle>()
                    .0
                    .clone(),
                |this, _, cx| {
                    let sources = Self::databases(cx);
                    if sources != this.sources {
                        this.sources = sources;
                        cx.notify();
                    }
                },
            ),
            cx.subscribe(&settings, |this, _, _: &SettingsChanged, cx| {
                this.redraw(cx)
            }),
        ]
    }

    fn observe_prefs(cx: &mut Context<Self>) {
        crate::prefs::observe(cx, |prefs| {
            (
                prefs.repertoire_study.clone(),
                prefs.repertoire_opening.clone(),
                prefs.repertoire_color,
                prefs.repertoire_chapter.clone(),
            )
        });
    }

    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Repertoire {
        Self::observe_prefs(cx);
        let board = cx.new(|_| ChessBoard::new(BoardState::start()));
        let (move_box, typed) = crate::game::surface::MoveBox::new(Self::typed_move, window, cx);
        let study_select = cx.new(|cx| SelectState::new(Vec::<Choice>::new(), None, window, cx));
        let chapter_select = cx.new(|cx| SelectState::new(Vec::<Choice>::new(), None, window, cx));
        let trainer = cx.entity().downgrade();
        let voice = crate::voice::handle(cx);
        let mut subscriptions = vec![
            cx.subscribe(&voice, |this, _, event: &crate::voice::VoiceEvent, cx| {
                this.voice_heard(event, cx)
            }),
            cx.observe(&voice, |_, _, cx| cx.notify()),
            crate::core::profile_changes(
                cx,
                &[kchess_contracts::types::ProfileArea::Repertoire],
                move |cx| {
                    trainer
                        .update(cx, |trainer, cx| trainer.load_misses(cx))
                        .ok();
                },
            ),
            cx.subscribe(&board, |this, _, event: &BoardEvent, cx| {
                if let BoardEvent::Move(uci) = event {
                    this.play(uci, cx);
                }
            }),
            typed,
            cx.subscribe(
                &study_select,
                |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                    if let SelectEvent::Confirm(Some(value)) = event {
                        crate::prefs::set(
                            cx,
                            ViewPreference::RepertoireStudy(Some(RepertoireStudy::from(
                                value.to_string(),
                            ))),
                        );
                        this.refresh_selects_soon(cx);
                        this.rebuild(cx);
                    }
                },
            ),
            cx.subscribe(
                &chapter_select,
                |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                    if let SelectEvent::Confirm(Some(value)) = event {
                        crate::prefs::set(
                            cx,
                            ViewPreference::RepertoireChapter(Some(RepertoireChapter::from(
                                value.to_string(),
                            ))),
                        );
                        this.rebuild(cx);
                    }
                },
            ),
        ];
        subscriptions.extend(Self::follow_app(cx));
        let mut drill = Repertoire {
            studies: Self::studies_of(cx),
            misses: Keyed::default(),
            schedule: Keyed::default(),
            misses_read: crate::loading::Epoch::default(),
            target: None,
            line_missed: false,
            reviewing: false,
            drill: None,
            drill_for: None,
            preparing: false,
            note: String::new(),
            drill_task: None,
            roots: Vec::new(),
            at: None,
            feedback: None,
            hint: Vec::new(),
            lines: 0,
            correct: 0,
            wrong: 0,
            saving: false,
            making: false,
            sources: Self::databases(cx),
            reply: None,
            board,
            layout: PlayLayout::under(tab_bar_height::<crate::Tab, _>, cx),
            move_box,
            voice: VoiceMoves::new(crate::voice::VoiceSource::Repertoire, cx),
            study_select,
            chapter_select,
            stale_selects: false,
            built_for: None,
            _subscriptions: subscriptions,
        };
        drill.refresh_selects(window, cx);
        drill.load_misses(cx);
        drill.rebuild(cx);
        drill
    }
}

impl Render for Repertoire {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let opening = Self::opening(cx);
        if self.studies.is_empty() && opening.is_none() {
            return self.render_nothing(window, &palette, cx);
        }
        let drills_opening = Self::drills_opening(cx);
        let color = Self::color(cx);
        let your_turn = self.your_turn(cx);
        let move_box_row = if self.at.is_some() {
            widgets::MOVE_BOX_ROW
        } else {
            px(0.)
        };
        let (board_size, panel_height) = self.layout.board_and_panel(move_box_row, window, cx);
        let board_column = v_flex()
            .id("repertoire-column")
            .test_support()
            .w(board_size)
            .flex_none()
            .gap(widgets::STACK_GAP);
        let board_column = self.with_board(board_column, drills_opening, your_turn, &palette, cx);
        let help = help_popover(drills_opening);
        let chapters = self.study(cx).map_or(0, |study| study.chapters.len());
        let summary = self.summary(cx);
        let schedule = schedule_text(&summary, kchess_games::now_ms() as f64);
        let panel = widgets::side_panel(&palette)
            .id("repertoire-panel")
            .test_support()
            .h(panel_height)
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .gap(space::M)
            .child(panel_head(help, &palette, cx))
            .child(run::field(
                text::practice::LINES_FROM.as_str(),
                Select::new(&self.study_select)
                    .small()
                    .placeholder(text::practice::CHOOSE_AN_OPENING_OR_STUDY)
                    .accessibility_label(text::practice::LINES_FROM),
                &palette,
            ))
            .when(!drills_opening && chapters > 1, |panel| {
                panel.child(run::field(
                    text::practice::CHAPTER.as_str(),
                    Select::new(&self.chapter_select)
                        .small()
                        .accessibility_label(text::practice::CHAPTER),
                    &palette,
                ))
            })
            .child(run::field(
                text::practice::YOU_PLAY.as_str(),
                color_pills(color, &palette, cx),
                &palette,
            ))
            .when(drills_opening && self.preparing, |panel| {
                panel.child(widgets::loading(
                    text::practice::LOADING_POPULAR_REPLIES,
                    &palette,
                ))
            })
            .children(self.opening_note(drills_opening, &palette))
            .children(
                self.feedback
                    .as_ref()
                    .filter(|_| self.at.is_some())
                    .map(feedback_banner),
            )
            .child(div().text_size(font::LARGE).child(self.tally()))
            .children(schedule.map(|text| {
                div()
                    .id("repertoire-due")
                    .test_support()
                    .aria_label(SharedString::from(text.clone()))
                    .text_size(font::LARGE)
                    .text_color(palette.text_muted)
                    .child(text)
            }))
            .child(self.render_actions(drills_opening, your_turn, summary.due, &palette, cx))
            .children(
                self.node_comment()
                    .filter(|text| !text.is_empty())
                    .map(|text| comment_note(text, &palette)),
            );
        div()
            .size_full()
            .child(
                self.layout
                    .render("repertoire", board_column, panel, window, cx),
            )
            .into_any_element()
    }
}

pub(crate) fn train_study(id: String, window: &mut Window, cx: &mut App) {
    kchess_ui_nav::link::follow(kchess_ui_nav::link::Link::TrainStudy(id), window, cx);
}

pub(crate) fn choose_study(id: String, color: Option<Color>, cx: &mut App) {
    crate::prefs::set(
        cx,
        ViewPreference::RepertoireStudy(Some(RepertoireStudy::from(id))),
    );
    let Some(color) = color else {
        return;
    };
    crate::prefs::set(cx, ViewPreference::RepertoireColor(Some(color.into())));
    crate::prefs::set(
        cx,
        ViewPreference::RepertoireChapter(Some(RepertoireChapter::All)),
    );
}

pub(crate) fn choose_opening(choice: kchess_ui_board::game::OpeningChoice, cx: &mut App) {
    crate::prefs::set(cx, ViewPreference::RepertoireOpening(Some(choice)));
    crate::prefs::set(
        cx,
        ViewPreference::RepertoireStudy(Some(RepertoireStudy::Opening)),
    );
}

#[cfg(test)]
mod tests {
    use super::Keyed;
    use super::TreeNode;
    use super::due_in;
    use super::expected_text;
    use super::leads_to;
    use super::pick_weak;
    use super::player_names;
    use super::schedule_text;
    use super::study_roots;
    use super::to_play;
    use super::weakness;
    use super::{Kind, RepertoireAction, same_move_at};
    use kchess_contracts::calls;
    use kchess_contracts::types::Library;
    use kchess_contracts::types::StudyChapter as Chapter;
    use kchess_domain::training::repertoire_lines::merge;
    use kchess_domain::training::repetition::Summary;
    use serde_json::json;
    use shakmaty::Color;

    #[gpui_kit::test]
    fn a_study_line_is_drilled_to_its_end(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let (mut app, script) = kchess_ui_board::testing::Started::scripted(cx);
        script
            .answer::<calls::PracticeLibrary>(Library::default())
            .answer::<calls::RecordRepertoireMiss>(Default::default())
            .answer::<calls::ReviewRepertoireLine>(Default::default());
        let library: Library = serde_json::from_value(json!({
            "studies": [{
                "id": "s1", "name": "Italian", "pgn": "", "updatedAt": 1,
                "chapters": [{ "id": "c1", "name": "Main", "pgn": "1. e4 e5 2. Nf3" }],
            }],
            "games": [], "mistakes": [], "sessions": {}, "joinedTournaments": [],
            "repertoireMisses": {}, "repertoireSchedule": {},
        }))
        .expect("a library");
        let trainer = app.with_window(|window, cx| {
            crate::studies::init(&library, cx);
            crate::prefs::set(
                cx,
                crate::prefs::ViewPreference::RepertoireStudy(Some(
                    kchess_contracts::types::RepertoireStudy::Study("s1".into()),
                )),
            );
            cx.new(|cx| super::Repertoire::new(window, cx))
        });
        app.cx().run_until_parked();
        let wait = |app: &mut kchess_ui_board::testing::Started| {
            app.cx()
                .executor()
                .advance_clock(std::time::Duration::from_secs(2));
            app.cx().run_until_parked();
        };
        app.with_window(|_, cx| {
            trainer.update(cx, |trainer, cx| {
                assert_eq!(trainer.roots.len(), 1, "the chapter's line");
                assert!(trainer.your_turn(cx), "White starts");
                assert_eq!(
                    trainer.actions(cx),
                    [RepertoireAction::ShowMove, RepertoireAction::Restart]
                );
                trainer.play("e2e4", cx);
                assert_eq!(trainer.correct, 1);
                assert!(!trainer.your_turn(cx), "the reply comes");
            })
        });
        wait(&mut app);
        app.with_window(|_, cx| {
            trainer.update(cx, |trainer, cx| {
                assert!(trainer.your_turn(cx), "Black replied");
                trainer.play("d2d4", cx);
                assert_eq!((trainer.correct, trainer.wrong), (1, 1));
                let feedback = trainer.feedback.as_ref().expect("feedback");
                assert!(feedback.kind == Kind::Wrong);
                assert_eq!(feedback.detail.as_deref(), Some("Expected Nf3"));
                assert_eq!(trainer.hint_shown(), 1, "the expected move is drawn");
                assert!(trainer.has_misses(cx));
                assert!(trainer.actions(cx).contains(&RepertoireAction::Forget));
                trainer.show_answer(cx);
                assert!(trainer.line_missed);
                trainer.play("g1f3", cx);
                assert_eq!((trainer.correct, trainer.lines), (2, 1), "the line ends");
                let feedback = trainer.feedback.as_ref().expect("feedback");
                assert_eq!(feedback.text, "End of this line");
            })
        });
        wait(&mut app);
        assert_eq!(script.count::<calls::RecordRepertoireMiss>(), 1);
        let reviewed = script.calls::<calls::ReviewRepertoireLine>();
        assert_eq!(reviewed.len(), 1, "{reviewed:?}");
        assert_eq!(
            reviewed[0][2], false,
            "a line with a miss is answered wrong"
        );
        app.with_window(|_, cx| {
            let trainer = trainer.read(cx);
            assert!(trainer.your_turn(cx), "the next line starts");
            assert!(!trainer.line_missed);
        });
    }

    #[test]
    fn castling_either_way_is_the_same_move() {
        let castles = "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1";
        assert!(same_move_at(castles, "e1h1", "e1g1"));
        assert!(!same_move_at(castles, "e1g1", "e1c1"));
        let black = "r3k2r/8/8/8/8/8/8/R3K2R b KQkq - 0 1";
        assert!(same_move_at(black, "e8c8", "e8a8"));
    }

    #[test]
    fn players_sharing_a_name_are_told_apart_by_their_databases() {
        assert_eq!(
            player_names(&[
                ("1", "Magnus", "Carlsen blitz"),
                ("2", "magnus", "Carlsen classical"),
                ("3", "Hikaru", "Nakamura"),
            ]),
            [
                ("1".to_string(), "Carlsen blitz".to_string()),
                ("2".to_string(), "Carlsen classical".to_string()),
                ("3".to_string(), "Hikaru".to_string()),
            ]
        );
        assert!(player_names(&[]).is_empty());
    }

    #[test]
    fn a_wrong_move_is_told_what_was_expected() {
        assert_eq!(expected_text(&["Nf3", "Nc3"]), "Expected Nf3 or Nc3");
        assert_eq!(expected_text(&[]), "Expected nothing (line ended)");
    }

    fn chapter(pgn: &str) -> Chapter {
        Chapter {
            id: pgn.into(),
            name: pgn.into(),
            pgn: pgn.into(),
        }
    }

    #[test]
    fn a_finished_line_has_nothing_to_play() {
        let roots = study_roots(&[chapter("1. e4 e5")]);
        let e4 = &roots[0].children[0];
        let e5 = &e4.children[0];
        assert!(to_play(&roots[0], Color::White));
        assert!(to_play(e4, Color::Black));
        assert!(!to_play(e5, Color::White));
        assert!(!to_play(e5, Color::Black));
    }

    #[test]
    fn a_rook_move_is_not_castling() {
        assert!(!same_move_at(
            "1k6/8/8/8/8/8/8/K3R3 w - - 0 1",
            "e1h1",
            "e1g1"
        ));
    }

    #[test]
    fn missed_lines_come_up_more_often() {
        let mut tree = TreeNode::new(None);
        let e4 = tree.add_move("", "e2e4").unwrap();
        tree.add_move("", "d2d4").unwrap();
        let fen = tree.node_at(&e4).fen.clone();
        let table = Keyed(vec![(fen, serde_json::Number::from(3))]);
        let children: Vec<&TreeNode> = tree.children.iter().collect();
        assert_eq!(weakness(children[0], Some(&table)), 3.);

        assert_eq!(pick_weak(&children, Some(&table), 0.8), Some(0));
        assert_eq!(pick_weak(&children, Some(&table), 0.9), Some(1));
        assert_eq!(pick_weak(&[], Some(&table), 0.5), None);
        let mut other = TreeNode::new(None);
        other.add_move("", "c2c4").unwrap();
        merge(&mut tree, other);
        assert_eq!(tree.children.len(), 3);
    }

    #[test]
    fn a_path_leads_to_the_lines_through_it() {
        assert!(leads_to("e2e4", "e2e4 e7e5"));
        assert!(leads_to("e2e4 e7e5", "e2e4 e7e5"));
        assert!(!leads_to("e2e4 e7e6", "e2e4 e7e5 g1f3"));
    }

    #[test]
    fn the_schedule_reads_as_due_lines_or_the_next_one() {
        let now = 1_000_000_000.;
        let summary = |due, next_due| Summary {
            due,
            new: 0,
            next_due,
        };
        assert_eq!(schedule_text(&summary(0, None), now), None);
        assert_eq!(
            schedule_text(&summary(1, Some(now)), now).as_deref(),
            Some("1 line due")
        );
        assert_eq!(
            schedule_text(&summary(3, None), now).as_deref(),
            Some("3 lines due")
        );
        assert_eq!(
            schedule_text(&summary(0, Some(now + 86_400_000.)), now).as_deref(),
            Some("Next line due in 1 day")
        );
        assert_eq!(due_in(now + 30_000., now), "in 1 min");
        assert_eq!(due_in(now + 3. * 3_600_000., now), "in 3 h");
        assert_eq!(due_in(now + 6. * 86_400_000., now), "in 6 days");
    }
}
