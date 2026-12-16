use crate::log::ResultExt as _;
use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui_kit::{App, AppContext as _, Context, Entity, Global};
use kchess_contracts::Level;
use kchess_contracts::calls;
use kchess_contracts::check::{ArchivedGame, LibraryId, SessionBase};
use kchess_contracts::types::{Library, PlayedGame, ProfileArea, SessionDocument, SessionKind};
use kchess_ui::text;
use std::sync::Arc;

use crate::core::{Answer, AppCore, CoreBridge, Reads};
use crate::quit::{BoxedSave, Saved};
use crate::writer::{Store, Writer};

enum Write {
    Game(PlayedGame),
    Remove(String),
    Session(SessionKind, SessionDocument),
    Read(SessionKind, Option<Option<SessionDocument>>),
}

impl Write {
    fn key(&self) -> String {
        match self {
            Self::Game(game) => format!("game:{}", game.id),
            Self::Remove(id) => format!("game:{id}"),
            Self::Session(kind, _) | Self::Read(kind, _) => format!("session:{}", kind.as_str()),
        }
    }
}

pub struct PlayedGames {
    games: Vec<PlayedGame>,
    revision: u64,
    pub error: Option<String>,
    writes: Writer<Write>,
    reads: Reads,
}

#[derive(Clone)]
pub struct PlayedHandle(pub Entity<PlayedGames>);

impl Global for PlayedHandle {}

pub fn init(library: &Library, cx: &mut App) {
    let games = library.games.clone();
    let (outcomes, mut failed) = mpsc::unbounded::<Option<String>>();
    let saving = Saving {
        core: Arc::clone(&cx.global::<AppCore>().bridge),
        refused: Vec::new(),
        failing: false,
        outcomes,
        read: std::collections::BTreeMap::new(),
        in_doubt: std::collections::BTreeMap::new(),
    };
    let writes = Writer::start(
        saving,
        text::services::THE_GAME_HISTORY_IS_CLOSED.as_str(),
        cx,
    );
    let entity = cx.new(|_| PlayedGames {
        games,
        revision: 0,
        error: None,
        writes,
        reads: Reads::default(),
    });
    cx.spawn({
        let entity = entity.downgrade();
        async move |cx| {
            while let Some(outcome) = failed.next().await {
                entity
                    .update(cx, |this, cx| {
                        if outcome.is_some() {
                            this.reload(cx);
                        }
                        this.error = outcome;
                        cx.notify();
                    })
                    .ok();
            }
        }
    })
    .detach();
    crate::quit::on_quit(cx, {
        let entity = entity.clone();
        move |cx| Some(entity.read(cx).flushed())
    });
    crate::core::on_profile_change(cx, &[ProfileArea::PlayedGames], {
        let entity = entity.downgrade();
        move |cx| {
            entity.update(cx, |games, cx| games.reload(cx)).ok();
        }
    });
    cx.set_global(PlayedHandle(entity));
}

struct Saving {
    core: Arc<CoreBridge>,
    refused: Vec<(Write, String)>,
    failing: bool,
    outcomes: mpsc::UnboundedSender<Option<String>>,
    read: std::collections::BTreeMap<&'static str, Option<SessionDocument>>,
    in_doubt: std::collections::BTreeMap<&'static str, Vec<SessionDocument>>,
}

impl Saving {
    async fn send(&mut self, write: Write) {
        let based_on = match &write {
            Write::Read(kind, read) => {
                self.in_doubt.remove(kind.as_str());
                match read {
                    Some(session) => self.read.insert(kind.as_str(), session.clone()),
                    None => self.read.remove(kind.as_str()),
                };
                return;
            }
            Write::Session(kind, _) => self
                .read
                .get(kind.as_str())
                .map(|session| SessionBase::of(session.as_ref())),
            _ => None,
        };
        let checked = based_on.is_some();
        let mut result = send(&self.core, &write, based_on).await;
        if let Write::Session(kind, session) = &write {
            let in_doubt = self.in_doubt.remove(kind.as_str()).unwrap_or_default();
            for written in in_doubt.iter().rev().filter(|_| checked) {
                if !result.as_ref().is_err_and(crate::studies::is_stale) {
                    break;
                }
                result = send(&self.core, &write, Some(SessionBase::of(Some(written)))).await;
            }
            match &result {
                Err(cause) if cause.may_have_been_done() => {
                    let written = in_doubt.into_iter().chain([session.clone()]);
                    self.in_doubt.insert(kind.as_str(), written.collect());
                }
                Err(cause) if !crate::studies::is_stale(cause) => {
                    self.in_doubt.insert(kind.as_str(), in_doubt);
                }
                _ => {}
            }
        }
        if let (Ok(()), Write::Session(kind, session)) = (&result, &write)
            && let Some(read) = self.read.get_mut(kind.as_str())
        {
            *read = Some(session.clone());
        }
        let key = write.key();
        self.refused.retain(|(kept, _)| kept.key() != key);
        match result {
            Err(cause) => {
                crate::log::write(
                    Level::Warn,
                    "history",
                    &format!("saving a game failed: {}", cause.message),
                );
                let _ = self.outcomes.unbounded_send(Some(cause.message.clone()));
                self.refused.push((write, cause.message));
                self.failing = true;
            }
            Ok(()) if self.failing => {
                let _ = self.outcomes.unbounded_send(None);
                self.failing = false;
            }
            Ok(()) => {}
        }
    }
}

impl Store for Saving {
    type Write = Write;

    async fn write(&mut self, write: Write) {
        self.send(write).await;
    }

    async fn flush(&mut self, retry: bool) -> Saved {
        if retry {
            let again: Vec<Write> = self.refused.drain(..).map(|(write, _)| write).collect();
            for write in again {
                self.send(write).await;
            }
        }
        match self.refused.first() {
            Some((_, cause)) => Err(text::services::a_game_could_not_be_saved(cause)),
            None => Ok(()),
        }
    }
}

async fn send(
    core: &CoreBridge,
    write: &Write,
    based_on: Option<SessionBase>,
) -> Result<(), kchess_contracts::CoreError> {
    match write {
        Write::Game(game) => core
            .request(calls::SaveArchivedGame {
                game: ArchivedGame::of(game),
            })
            .await
            .map(drop),
        Write::Remove(id) => {
            core.request(calls::build(|| {
                Ok(calls::RemoveArchivedGame {
                    id: LibraryId::new(id.clone())?,
                })
            }))
            .await
        }
        Write::Session(kind, session) => {
            core.request(calls::SaveSession {
                kind: *kind,
                session: session.clone(),
                based_on,
            })
            .await
        }
        Write::Read(..) => Ok(()),
    }
}

impl PlayedGames {
    pub fn games(&self) -> &[PlayedGame] {
        &self.games
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn changed(&mut self) {
        self.revision += 1;
    }

    pub fn save(&mut self, game: PlayedGame, cx: &mut Context<Self>) {
        self.games.retain(|entry| entry.id != game.id);
        self.games.insert(0, game.clone());
        self.changed();
        self.reads.edited();
        self.writes.send(Write::Game(game));
        cx.notify();
    }

    pub fn remove(&mut self, id: &str, cx: &mut Context<Self>) -> Option<(usize, PlayedGame)> {
        let index = self.games.iter().position(|entry| entry.id == id)?;
        let game = self.games.remove(index);
        self.changed();
        self.reads.edited();
        self.writes.send(Write::Remove(id.to_string()));
        cx.notify();
        Some((index, game))
    }

    pub fn restore(&mut self, index: usize, game: PlayedGame, cx: &mut Context<Self>) {
        self.games.retain(|entry| entry.id != game.id);
        self.games.insert(index.min(self.games.len()), game.clone());
        self.changed();
        self.reads.edited();
        self.writes.send(Write::Game(game));
        cx.notify();
    }

    pub fn save_session(&self, kind: SessionKind, session: SessionDocument) {
        self.writes.send(Write::Session(kind, session));
    }

    pub fn read_session(&self, kind: SessionKind, read: Option<Option<SessionDocument>>) {
        self.writes.send(Write::Read(kind, read));
    }

    pub fn flushed(&self) -> BoxedSave {
        self.writes.flushed()
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let read = self.reads.start();
        let written = self.writes.written();
        cx.spawn(async move |this, cx| {
            let _ = written.await;
            let Ok(library) = this.update(cx, |_, cx| {
                cx.global::<AppCore>().request(calls::PlayedGames {})
            }) else {
                return;
            };
            if let Some(games) = library.await.warn_on_err() {
                this.update(cx, |this, cx| match this.reads.answer(read) {
                    Answer::Show => {
                        this.games = games;
                        this.changed();
                        cx.notify();
                    }
                    Answer::Again => this.reload(cx),
                    Answer::Superseded => {}
                })
                .ok();
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use gpui_kit::TestAppContext;
    use kchess_contracts::calls;
    use kchess_contracts::types::{SessionDocument, SessionKind};
    use kchess_contracts::{CoreError, ErrorKind};
    use kchess_domain::games::local::LocalGame;

    use super::{Saving, Write};
    use crate::writer::Store as _;

    fn session(moves: &[&str]) -> SessionDocument {
        let mut game = LocalGame::resume(None, 0.).expect("a new game");
        for uci in moves {
            game.play(uci, 1.);
        }
        SessionDocument::Local(game.session(9.))
    }

    #[gpui_kit::test]
    fn a_game_goes_on_after_a_save_whose_answer_was_lost(cx: &mut TestAppContext) {
        let script = cx.update(|cx| {
            gpui_kit::init(cx);
            crate::scripted::start(cx)
        });
        let stored: Arc<Mutex<Option<SessionDocument>>> = Arc::default();
        let lost = Arc::new(Mutex::new(true));
        script.on::<calls::SaveSession>({
            let (stored, lost) = (Arc::clone(&stored), Arc::clone(&lost));
            move |call| {
                let mut stored = stored.lock().unwrap();
                let base = call.based_on.clone().expect("a base").session;
                if base != *stored && stored.as_ref() != Some(&call.session) {
                    return Err(
                        CoreError::new(kchess_contracts::said::READ).with_kind(ErrorKind::Conflict)
                    );
                }
                *stored = Some(call.session.clone());
                if *lost.lock().unwrap() {
                    return Err(
                        CoreError::new(kchess_contracts::said::READ).with_kind(ErrorKind::Offline)
                    );
                }
                Ok(())
            }
        });
        let core = cx.update(|cx| Arc::clone(&cx.global::<crate::core::AppCore>().bridge));
        let (outcomes, _heard) = futures::channel::mpsc::unbounded();
        let mut saving = Saving {
            core,
            refused: Vec::new(),
            failing: false,
            outcomes,
            read: Default::default(),
            in_doubt: Default::default(),
        };
        let kind = SessionKind::Local;
        let last = session(&["e2e4", "e7e5", "g1f3"]);
        let expected = last.clone();
        let left = cx.foreground_executor().block_test(async move {
            saving.write(Write::Read(kind, Some(None))).await;
            for moves in [&["e2e4"][..], &["e2e4", "e7e5"]] {
                saving.write(Write::Session(kind, session(moves))).await;
            }
            *lost.lock().unwrap() = false;
            saving.write(Write::Session(kind, last)).await;
            saving.flush(false).await
        });
        assert_eq!(left, Ok(()));
        assert_eq!(*stored.lock().unwrap(), Some(expected));
    }
}
