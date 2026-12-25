use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::Level;
use kchess_contracts::types::RunKind;
use kchess_domain::training::endgames::{self, EndgameGoal, Status};
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui_app::runs::Records;
use shakmaty::Color;

use super::courses::{TrainerEvent, finished};
use super::endgame_board::{
    Play, PlaysOut, Shown, board_column, engine_error, engine_missing, flip_button, hint_button,
    last_move, takeback_button, taken_back, voice_bar,
};
use super::endgames::{Drill, drills};
use super::engine_move::{EngineMove, HasEngine};
use super::run::{self, TrainingItem};
use crate::theme::Palette;
use crate::voice::moves::{Offer, Said, Turn, VoiceMoves, offered_grammar};
use crate::widgets::{self, Tone};
use kchess_domain::voice::PuzzleCommand;
use kchess_ui::icon;
use kchess_ui_nav::play_layout::{PANEL_MAX, PANEL_MIN};

pub(crate) type Group = (&'static str, text::Message);

pub(crate) const GROUPS: [Group; 3] = [
    (group::BASIC_MATES, text::practice::BASIC_MATES),
    (group::PAWN_ENDINGS, text::practice::PAWN_ENDINGS),
    (group::ROOK_ENDINGS, text::practice::ROOK_ENDINGS),
];

use kchess_domain::training::endgames::{group, san_from};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DrillAction {
    Hint,
    TakeBack,
    Flip,
    Restart,
}

pub struct EndgameDrills {
    set: Vec<Drill>,
    groups: Vec<Group>,
    drill: Drill,
    moves: Vec<String>,
    hint: Option<String>,
    flipped: bool,
    records: Records,
    recorded: bool,
    engine: EngineMove,
    play: Play,
}

impl EventEmitter<TrainerEvent> for EndgameDrills {}

impl HasEngine for EndgameDrills {
    fn engine(&mut self) -> &mut EngineMove {
        &mut self.engine
    }
}

impl PlaysOut for EndgameDrills {
    fn voice_moves(&mut self) -> &mut VoiceMoves {
        &mut self.play.voice
    }

    fn on_move(&mut self, uci: &str, cx: &mut Context<Self>) {
        if !self.your_turn() {
            self.redraw(cx);
            return;
        }
        self.hint = None;
        self.moves.push(uci.to_string());
        let san = san_from(&self.drill.fen, &self.moves);
        crate::sound::move_sound(
            san.last().map_or("", String::as_str),
            crate::sound::By::Player,
            cx,
        );
        self.moved(cx);
    }

    fn typed_move(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let setup = self.setup();
        if let Some(uci) = self.play.move_box.take_at(&setup, window, cx) {
            self.on_move(&uci, cx);
        }
    }

    fn redraw(&mut self, cx: &mut Context<Self>) {
        self.sync_voice(cx);
        let status = self.status();
        let before = last_move(&self.moves, |earlier| self.status_after(earlier).fen);
        let shown = Shown {
            fen: &status.fen,
            last: before.as_ref().map(|(fen, last)| (fen.as_str(), *last)),
            player: self.player(),
            flipped: self.flipped,
            your_turn: self.your_turn(),
            hint: self.hint.as_deref(),
            reveal: status.over,
        };
        let Some(state) = shown.state(|_| {}, cx) else {
            return;
        };
        self.play
            .board
            .update(cx, |board, cx| board.set_state(state, cx));
        cx.notify();
    }

    fn voice_heard(&mut self, event: &crate::voice::VoiceEvent, cx: &mut Context<Self>) {
        let setup = self.setup();
        let turn = Turn {
            taking: self.your_turn(),
            idle: self
                .status()
                .over
                .then_some(text::practice::SAY_RETRY_TO_PLAY_IT_AGAIN.as_str()),
            immediate: false,
        };
        let offers = self.voice_offers();
        let Some(said) = self
            .play
            .voice
            .hear_offered(event, &setup, turn, &offers, cx)
        else {
            return;
        };
        match said {
            Said::Play(uci) => self.on_move(&uci, cx),
            Said::Command(PuzzleCommand::Hint) => self.act(DrillAction::Hint, cx),
            Said::Command(PuzzleCommand::Retry) => self.act(DrillAction::Restart, cx),
            Said::Command(
                PuzzleCommand::Next
                | PuzzleCommand::Back
                | PuzzleCommand::ShowMove
                | PuzzleCommand::RestartLine,
            )
            | Said::Nothing => {}
        }
        cx.notify();
    }
}

impl EndgameDrills {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> EndgameDrills {
        Self::of(drills().to_vec(), GROUPS.to_vec(), window, cx)
    }

    pub(crate) fn of(
        set: Vec<Drill>,
        groups: Vec<Group>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> EndgameDrills {
        let play = Play::new(window, cx);
        let first = set.first().cloned().unwrap_or_else(|| drills()[0].clone());
        let mut page = EndgameDrills {
            set,
            groups,
            drill: first,
            moves: Vec::new(),
            hint: None,
            flipped: false,
            records: Records::default(),
            recorded: false,
            engine: EngineMove::default(),
            play,
        };
        page.records.load(
            RunKind::Endgame,
            "practice",
            |this: &mut Self| &mut this.records,
            cx,
        );
        EngineMove::check(cx);
        page.redraw(cx);
        page.engine_turn(cx);
        page
    }

    pub(crate) fn add(&mut self, more: Vec<Drill>, cx: &mut Context<Self>) {
        for drill in more {
            if !self.set.iter().any(|known| known.id == drill.id) {
                self.set.push(drill);
                cx.notify();
            }
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn drill(&self) -> &Drill {
        &self.drill
    }

    fn status_after(&self, moves: &[String]) -> Status {
        let drill = &self.drill;
        endgames::evaluate(&drill.fen, moves, drill.player, drill.goal).unwrap_or_else(|cause| {
            crate::log::write(
                Level::Warn,
                "endgame-drill",
                &format!("{}: {cause}", drill.id),
            );
            Status {
                over: false,
                success: None,
                title: kchess_domain::said::Said::data(String::new()),
                detail: None,
                turn: "",
                fen: String::new(),
            }
        })
    }

    fn status(&self) -> Status {
        self.status_after(&self.moves)
    }

    fn player(&self) -> Color {
        self.drill.player
    }

    fn setup(&self) -> kchess_domain::variant::Setup {
        kchess_domain::variant::Setup::standard_at(self.status().fen)
    }

    fn your_turn(&self) -> bool {
        let status = self.status();
        !status.over && status.turn == kchess_domain::color::name(self.drill.player)
    }

    fn restart(&mut self, next: Option<Drill>, cx: &mut Context<Self>) {
        self.engine.cancel(cx);
        if let Some(next) = next {
            self.drill = next;
        }
        self.moves.clear();
        self.hint = None;
        self.recorded = false;
        self.flipped = false;
        self.moved(cx);
    }

    fn moved(&mut self, cx: &mut Context<Self>) {
        self.engine_turn(cx);
        self.record(cx);
        self.redraw(cx);
    }

    fn engine_turn(&mut self, cx: &mut Context<Self>) {
        let status = self.status();
        if status.over
            || status.turn == kchess_domain::color::name(self.drill.player)
            || self.engine.thinking
        {
            return;
        }
        let (fen, moves) = (self.drill.fen.clone(), self.moves.clone());
        EngineMove::ask(
            self,
            &fen,
            &moves,
            350,
            true,
            |this, reply, cx| {
                this.moves.push(reply);
                let san = san_from(&this.drill.fen, &this.moves);
                crate::sound::move_sound(
                    san.last().map_or("", String::as_str),
                    crate::sound::By::Opponent,
                    cx,
                );
                this.moved(cx);
            },
            cx,
        );
    }

    fn voice_listening(&self) -> bool {
        self.your_turn() || self.status().over
    }

    fn voice_offers(&self) -> Vec<Offer> {
        let actions = self.actions();
        vec![
            Offer::new(
                PuzzleCommand::Hint,
                actions.contains(&DrillAction::Hint),
                text::practice::HINT_SHOWN.as_str(),
                text::practice::NO_HINT_NOW.as_str(),
            ),
            Offer::new(
                PuzzleCommand::Retry,
                actions.contains(&DrillAction::Restart),
                text::practice::DRILL_RESTARTED.as_str(),
                text::practice::NOTHING_TO_RESTART.as_str(),
            ),
        ]
    }

    fn sync_voice(&mut self, cx: &mut Context<Self>) {
        let context = format!("{}:{}", self.drill.id, self.moves.len());
        let line = san_from(&self.drill.fen, &self.moves);
        let (grammar, listening) = (
            offered_grammar(&self.voice_offers()),
            self.voice_listening(),
        );
        self.play
            .voice
            .sync(&context, Some(line), grammar, listening, cx);
    }

    fn record(&mut self, cx: &mut Context<Self>) {
        let status = self.status();
        if !status.over || self.recorded {
            return;
        }
        self.recorded = true;
        let success = status.success == Some(true);
        let run = run::input(
            RunKind::Endgame,
            self.drill.id.clone(),
            if success { 1. } else { 0. },
            [
                ("moves", self.moves.len().div_ceil(2).into()),
                ("success", success.into()),
            ],
        );
        self.records.save(
            run,
            "practice",
            |this: &mut Self| &mut this.records,
            |_, _, _| {},
            cx,
        );
    }

    pub(crate) fn actions(&self) -> Vec<DrillAction> {
        let thinking = self.engine.thinking;
        let mut actions = Vec::new();
        if self.your_turn() && !thinking {
            actions.push(DrillAction::Hint);
        }
        if !self.moves.is_empty() && !thinking {
            actions.push(DrillAction::TakeBack);
        }
        actions.extend([DrillAction::Flip, DrillAction::Restart]);
        actions
    }

    pub(crate) fn act(&mut self, action: DrillAction, cx: &mut Context<Self>) {
        if !self.actions().contains(&action) {
            return;
        }
        match action {
            DrillAction::Hint => self.show_hint(cx),
            DrillAction::TakeBack => self.takeback(cx),
            DrillAction::Flip => self.flip(cx),
            DrillAction::Restart => self.restart(None, cx),
        }
    }

    fn flip(&mut self, cx: &mut Context<Self>) {
        self.flipped = !self.flipped;
        self.redraw(cx);
    }

    fn takeback(&mut self, cx: &mut Context<Self>) {
        if self.engine.thinking {
            return;
        }
        self.engine.cancel(cx);
        self.hint = None;
        self.moves = taken_back(&self.moves, |kept| {
            self.status_after(kept).turn == kchess_domain::color::name(self.drill.player)
        });
        self.recorded = false;
        self.moved(cx);
    }

    fn show_hint(&mut self, cx: &mut Context<Self>) {
        if !self.your_turn() || self.engine.thinking {
            return;
        }
        let (fen, moves) = (self.drill.fen.clone(), self.moves.clone());
        EngineMove::ask(
            self,
            &fen,
            &moves,
            600,
            false,
            |this, best, cx| {
                if this.your_turn() {
                    this.hint = Some(best);
                    this.redraw(cx);
                }
            },
            cx,
        );
    }
}

impl Render for EndgameDrills {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let status = self.status();
        let over = status.over;
        let thinking = self.engine.thinking;
        let missing = self.engine.ready == Some(false);
        let your_turn = self.your_turn();
        let (board_size, panel_height) =
            self.play
                .layout
                .board_and_panel(widgets::MOVE_BOX_ROW, window, cx);
        let sans = san_from(&self.drill.fen, &self.moves);
        let (tone, glyph, title, detail) = self.banner(&status, missing, thinking);
        let groups = self.training_groups();
        let page = cx.entity().downgrade();
        let set = self.set.clone();
        let panel = widgets::side_panel(&palette)
            .h(panel_height)
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .id("endgame-drill-panel")
            .test_support()
            .overflow_y_scroll()
            .child(self.render_head(&palette, cx))
            .child(widgets::hint(
                format!(
                    "{} {}",
                    if self.drill.goal == EndgameGoal::Win {
                        text::practice::CHECKMATE_WITHIN_50_MOVES
                    } else {
                        text::practice::HOLD_THE_DRAW
                    },
                    self.drill.idea
                ),
                &palette,
            ))
            .child(
                widgets::StatusBanner::new(tone, glyph, title.into())
                    .busy(thinking && !missing && !over)
                    .announce()
                    .when_some(detail.map(SharedString::from), |banner, value| {
                        banner.detail(value)
                    })
                    .when(missing, |banner| {
                        banner.extra(kchess_ui_nav::engine_setup::actions("engine-setup", None))
                    }),
            )
            .children(engine_error(&self.engine, &palette))
            .child(self.render_actions((over, thinking, your_turn), cx))
            .when(!self.moves.is_empty(), |panel| {
                panel.child(widgets::hint(
                    text::practice::moves(self.moves.len().div_ceil(2).into(), sans.join(" ")),
                    &palette,
                ))
            })
            .child(div().h(px(1.)).flex_none().bg(palette.border))
            .child(run::training_list(
                groups,
                &self.drill.id,
                move |id, _, cx| {
                    let next = set.iter().find(|drill| drill.id == id).cloned();
                    page.update(cx, |page, cx| page.restart(next, cx)).ok();
                },
                &palette,
            ));
        let voice = voice_bar(
            &self.play.voice,
            (
                "drill-voice",
                text::practice::SAY_E_FOUR_HINT_OR_RETRY.as_str(),
            ),
            self.voice_listening(),
            offered_grammar(&self.voice_offers()),
            cx,
        );
        let board_column = board_column(
            "drill-column",
            board_size,
            &self.play,
            your_turn,
            voice,
            &palette,
        );
        div().size_full().child(self.play.layout.render(
            "endgame-drills",
            board_column,
            panel,
            window,
            cx,
        ))
    }
}

impl EndgameDrills {
    fn banner(
        &self,
        status: &Status,
        missing: bool,
        thinking: bool,
    ) -> (Tone, Icon, String, Option<String>) {
        let over = status.over;
        let success = status.success == Some(true);
        if missing {
            engine_missing(text::practice::TO_USE_THE_DRILLS.as_str())
        } else if over {
            (
                if success { Tone::Win } else { Tone::Loss },
                if success {
                    icon("trophy")
                } else {
                    icon("flag")
                },
                text::said(&status.title),
                status.detail.as_ref().map(text::said),
            )
        } else if thinking {
            (
                Tone::Plain,
                icon("cpu"),
                text::practice::STOCKFISH_IS_THINKING.to_string(),
                None,
            )
        } else {
            (
                Tone::Plain,
                icon("mouse-pointer-click"),
                text::said(&status.title),
                status.detail.as_ref().map(text::said),
            )
        }
    }

    fn training_groups(&self) -> Vec<(Option<&'static str>, Vec<TrainingItem>)> {
        self.groups
            .iter()
            .map(|(key, label)| {
                (
                    Some(label.as_str()),
                    self.set
                        .iter()
                        .filter(|drill| drill.group == *key)
                        .map(|drill| TrainingItem {
                            id: drill.id.clone(),
                            title: drill.title.clone(),
                            done: finished(self.records.summary(), &drill.id),
                            aside: Some(drill.level.clone()),
                        })
                        .collect::<Vec<_>>(),
                )
            })
            .filter(|(_, items)| !items.is_empty())
            .collect()
    }

    fn render_head(&self, palette: &Palette, cx: &Context<Self>) -> impl IntoElement + use<> {
        h_flex()
            .items_start()
            .justify_between()
            .gap(space::S)
            .child(
                h_flex()
                    .gap(space::XS)
                    .min_w_0()
                    .child(
                        Button::new("drills-back")
                            .ghost()
                            .small()
                            .size(kchess_ui::widgets::ICON_TARGET)
                            .icon(icon("layout-grid"))
                            .accessibility_label(text::practice::ALL_COURSES)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.engine.cancel(cx);
                                cx.emit(TrainerEvent::Back);
                            })),
                    )
                    .child(widgets::heading(self.drill.title.clone(), palette)),
            )
            .child(widgets::view_toggles(cx))
    }

    fn render_actions(
        &self,
        (over, thinking, your_turn): (bool, bool, bool),
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        h_flex()
            .flex_wrap()
            .gap(space::S)
            .child(
                hint_button("drill-hint", your_turn && !thinking)
                    .on_click(cx.listener(|this, _, _, cx| this.show_hint(cx))),
            )
            .child(
                takeback_button("drill-takeback", !self.moves.is_empty() && !thinking)
                    .on_click(cx.listener(|this, _, _, cx| this.takeback(cx))),
            )
            .child(flip_button("drill-flip").on_click(cx.listener(|this, _, _, cx| this.flip(cx))))
            .child(
                Button::new("drill-restart")
                    .when(over, |button| button.primary())
                    .when(!over, |button| button.outline())
                    .icon(icon("rotate-ccw"))
                    .label(text::practice::RESTART)
                    .on_click(cx.listener(|this, _, _, cx| this.restart(None, cx))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Drill, DrillAction, EndgameDrills, PlaysOut as _};
    use kchess_contracts::calls;
    use kchess_contracts::types::{RunKind, RunSaved, RunSummary};
    use serde_json::json;

    fn summary() -> RunSummary {
        serde_json::from_value(json!({
            "kind": RunKind::Endgame, "best": {}, "recent": [], "total": 0,
        }))
        .expect("a summary")
    }

    fn queen_mate_in_two() -> Drill {
        serde_json::from_value(json!({
            "id": "kq-vs-k-test", "title": "Mate in two", "group": "Basic mates",
            "fen": "7k/8/6K1/8/8/8/8/3Q4 w - - 0 1", "player": "white", "goal": "win",
            "level": "easy", "idea": "",
        }))
        .expect("a drill")
    }

    #[gpui_kit::test]
    fn a_drill_is_played_against_the_engine_to_its_end(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let (mut app, script) = kchess_ui_board::testing::Started::scripted(cx);
        script.answer::<calls::RunSummary>(summary());
        script.answer::<calls::SaveRun>(RunSaved {
            summary: summary(),
            is_best: true,
        });
        crate::engine_move::testing::script_first_legal_moves(&script);
        let page = app.with_window(|window, cx| {
            cx.new(|cx| {
                EndgameDrills::of(
                    vec![queen_mate_in_two()],
                    vec![super::GROUPS[0]],
                    window,
                    cx,
                )
            })
        });
        app.cx().run_until_parked();
        app.with_window(|_, cx| {
            page.update(cx, |page, cx| {
                assert_eq!(page.drill().id, "kq-vs-k-test");
                assert!(page.your_turn());
                assert_eq!(
                    page.actions(),
                    [DrillAction::Hint, DrillAction::Flip, DrillAction::Restart]
                );
                page.act(DrillAction::TakeBack, cx);
                assert!(page.moves.is_empty(), "nothing to take back");
                page.act(DrillAction::Hint, cx);
            })
        });
        app.cx().run_until_parked();
        app.with_window(|_, cx| {
            page.update(cx, |page, cx| {
                assert!(page.hint.is_some(), "the engine's move is shown");
                page.act(DrillAction::Flip, cx);
                assert!(page.flipped);
                page.on_move("d1d2", cx);
                assert_eq!(page.hint, None, "a move clears the hint");
                assert!(!page.your_turn(), "Stockfish to move");
                assert!(page.engine.thinking);
                page.on_move("d2d8", cx);
                assert_eq!(page.moves, ["d1d2"], "not your turn");
            })
        });
        app.cx().run_until_parked();
        app.with_window(|_, cx| {
            page.update(cx, |page, cx| {
                assert_eq!(page.moves, ["d1d2", "h8g8"], "the king's one move");
                page.act(DrillAction::TakeBack, cx);
                assert!(page.moves.is_empty(), "back to your move");
            })
        });
        app.cx().run_until_parked();
        app.with_window(|_, cx| {
            page.update(cx, |page, cx| {
                page.on_move("d1d2", cx);
            })
        });
        app.cx().run_until_parked();
        app.with_window(|_, cx| {
            page.update(cx, |page, cx| {
                page.on_move("d2d8", cx);
                let status = page.status();
                assert!(status.over);
                assert_eq!(status.success, Some(true));
                assert!(page.recorded);
                assert!(!page.actions().contains(&DrillAction::Hint), "over");
                page.on_move("d8d1", cx);
                assert_eq!(page.moves.len(), 3, "nothing after the end");
            })
        });
        app.cx().run_until_parked();
        let saved = script.calls::<calls::SaveRun>();
        assert_eq!(saved.len(), 1, "{saved:?}");
        assert_eq!(saved[0][0]["variant"], "kq-vs-k-test");
        assert_eq!(
            saved[0][0]["detail"],
            json!({ "moves": 2, "success": true })
        );
        app.with_window(|_, cx| {
            page.update(cx, |page, cx| {
                page.act(DrillAction::Restart, cx);
                assert!(page.moves.is_empty() && !page.recorded && !page.flipped);
            })
        });
    }
}
