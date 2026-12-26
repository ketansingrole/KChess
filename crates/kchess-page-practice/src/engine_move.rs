use crate::loading::Epoch;
use gpui_kit::*;
use kchess_contracts::Level;
use kchess_contracts::calls;
use kchess_contracts::check::Moves;
use kchess_contracts::types::{BestMoveOptions, BestMoveOptionsFields, EngineLevel};

use crate::core::AppCore;

#[derive(Default)]
pub(crate) struct EngineMove {
    pub thinking: bool,
    pub error: Option<kchess_contracts::said::Said>,
    pub ready: Option<bool>,
    generation: Epoch,
    running: bool,
    search: Option<Task<()>>,
}

pub(crate) trait HasEngine: 'static + Sized {
    fn engine(&mut self) -> &mut EngineMove;
}

impl EngineMove {
    pub(crate) fn check<V: HasEngine>(cx: &mut Context<V>) {
        let status = cx
            .global::<AppCore>()
            .request(calls::EngineStatus { variant: None });
        // gpui-lints: allow(unguarded_answer) asked once, as the page is built
        cx.spawn(async move |this, cx| {
            let ready = matches!(status.await, Ok(status) if status.ready);
            this.update(cx, |view, cx| {
                view.engine().ready = Some(ready);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn ask<V: HasEngine>(
        view: &mut V,
        fen: &str,
        moves: &[String],
        movetime: u32,
        busy: bool,
        done: fn(&mut V, String, &mut Context<V>),
        cx: &mut Context<V>,
    ) {
        let engine = view.engine();
        let mine = engine.generation.start();
        engine.running = true;
        engine.thinking = busy;
        engine.error = None;
        let search = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::BestMove {
                moves: Moves::new(moves.to_vec())?,
                level: EngineLevel::Max,
                options: Some(BestMoveOptions::new(BestMoveOptionsFields {
                    fen: Some(fen.to_string()),
                    movetime: Some(movetime.into()),
                    ..BestMoveOptionsFields::default()
                })?),
            })
        }));
        let task = cx.spawn(async move |this, cx| {
            let reply = search.await;
            this.update(cx, |view, cx| {
                let engine = view.engine();
                if !engine.generation.is_current(mine) {
                    return;
                }
                engine.running = false;
                if busy {
                    engine.thinking = false;
                }
                match reply {
                    Ok(best) if !best.is_empty() => done(view, best, cx),
                    Ok(_) => {}
                    Err(cause) if !cause.aborted => {
                        crate::log::write(
                            Level::Warn,
                            "practice",
                            &format!("Engine move failed: {}", cause.message),
                        );
                        engine.error = Some(cause.said);
                    }
                    Err(_) => {}
                }
                cx.notify();
            })
            .ok();
        });
        view.engine().search = Some(task);
    }

    pub(crate) fn cancel(&mut self, cx: &mut App) {
        self.generation.invalidate();
        self.search = None;
        self.thinking = false;
        self.error = None;
        if !std::mem::take(&mut self.running) {
            return;
        }
        crate::position_engine::stop_engine("practice", cx);
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use kchess_contracts::calls;

    pub(crate) fn script_first_legal_moves(script: &kchess_ui_app::scripted::Script) {
        use shakmaty::fen::Fen;
        use shakmaty::uci::UciMove;
        use shakmaty::{CastlingMode, Chess, Position as _};
        script
            .on::<calls::BestMove>(|call| {
                let fen = call
                    .options
                    .and_then(|options| options.into_inner().fen)
                    .expect("a start position");
                let mut position: Chess = fen
                    .parse::<Fen>()
                    .expect("a FEN")
                    .into_position(CastlingMode::Standard)
                    .expect("a position");
                for uci in call.moves.into_vec() {
                    let m = uci
                        .parse::<UciMove>()
                        .expect("a move")
                        .to_move(&position)
                        .expect("a legal move");
                    position.play_unchecked(m);
                }
                let first = position.legal_moves().first().copied();
                Ok(first.map_or_else(String::new, |m| {
                    UciMove::from_move(m, CastlingMode::Standard).to_string()
                }))
            })
            .answer::<calls::StopEngine>(());
    }
}

#[cfg(test)]
mod tests {
    use super::{EngineMove, HasEngine};
    use gpui_kit::{AppContext as _, Context};

    #[derive(Default)]
    struct Page {
        engine: EngineMove,
    }

    impl HasEngine for Page {
        fn engine(&mut self) -> &mut EngineMove {
            &mut self.engine
        }
    }

    fn played(_: &mut Page, _: String, _: &mut Context<Page>) {}

    #[gpui_kit::test]
    fn a_quiet_search_after_a_busy_one_is_not_thinking(cx: &mut gpui_kit::TestAppContext) {
        let mut app = kchess_ui_board::testing::Started::new(cx);
        let (thinking, error) = app.with_window(|_, cx| {
            let page = cx.new(|_| Page::default());
            page.update(cx, |page, cx| {
                let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
                EngineMove::ask(page, start, &[], 100, true, played, cx);
                page.engine.error = Some(kchess_contracts::said::Said::data("The engine stopped"));
                EngineMove::ask(page, start, &[], 100, false, played, cx);
                (page.engine.thinking, page.engine.error.clone())
            })
        });
        assert!(!thinking);
        assert_eq!(error, None);
    }
}
