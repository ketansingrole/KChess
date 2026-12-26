use crate::log::ResultExt as _;
use kchess_contracts::calls;
use kchess_ui::text;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use gpui_kit::{App, AppContext as _, Context, Entity, Global};
use kchess_contracts::types::{
    Library, ProfileArea, Study, StudyCommand, StudyCommandFields, StudyCommandResult,
};
use kchess_contracts::{CoreError, ErrorKind, Level};

use crate::core::{Answer, AppCore, Reads};
use crate::quit::{BoxedSave, Saved};
use crate::writer::{Store, Writer};

const CLOSED: kchess_ui::text::Message = text::services::THE_STUDY_LIBRARY_IS_CLOSED;

pub const MAX_STUDIES: usize = 50;
pub const MAX_CHAPTERS: usize = 64;

enum Write {
    Command {
        command: StudyCommand,
        reply: Option<oneshot::Sender<Result<StudyCommandResult, CoreError>>>,
    },
    Track {
        key: (String, String),
        pgn: Option<String>,
    },
}

type Bases = HashMap<(String, String), String>;

pub fn is_stale(cause: &CoreError) -> bool {
    cause.kind == Some(ErrorKind::Conflict)
}

pub struct StudyLibrary {
    items: Rc<Vec<Study>>,
    pub error: Option<kchess_contracts::said::Said>,
    writes: Writer<Write>,
    reads: Reads,
}

#[derive(Clone)]
pub struct StudyHandle(pub Entity<StudyLibrary>);

impl Global for StudyHandle {}

pub fn init(library: &Library, cx: &mut App) {
    let items = library.studies.clone();
    let error = library.study_error.clone();
    let (answers, answered) = mpsc::unbounded();
    let core = Arc::clone(&cx.global::<AppCore>().bridge);
    let saving = Saving {
        send: Box::new(move |call| Box::pin(core.request(call))),
        unsaved: HashMap::new(),
        bases: Bases::new(),
        in_doubt: HashMap::new(),
        answers,
    };
    let writes = Writer::start(saving, CLOSED.as_str(), cx);
    let entity = cx.new(|_| StudyLibrary {
        items: Rc::new(items),
        error,
        writes,
        reads: Reads::default(),
    });
    show_answers(&entity, answered, cx);
    crate::quit::on_quit(cx, {
        let entity = entity.clone();
        move |cx| Some(entity.read(cx).flushed())
    });
    crate::core::on_profile_change(cx, &[ProfileArea::Studies], {
        let entity = entity.downgrade();
        move |cx| {
            entity.update(cx, |library, cx| library.reload(cx)).ok();
        }
    });
    cx.set_global(StudyHandle(entity));
}

fn existing_chapter_saved(command: &StudyCommandFields) -> Option<(String, String)> {
    let StudyCommandFields::Save {
        id: Some(id),
        chapter_id: Some(chapter),
        ..
    } = command
    else {
        return None;
    };
    (!id.is_empty() && !chapter.is_empty()).then(|| (id.clone(), chapter.clone()))
}

fn written_chapter(
    command: &StudyCommandFields,
    result: &StudyCommandResult,
) -> Option<((String, String), String)> {
    let StudyCommandFields::Save {
        id,
        chapter_id,
        pgn,
        ..
    } = command
    else {
        return None;
    };
    let id = result.id.as_deref().or(id.as_deref())?;
    let chapter = chapter_id
        .as_deref()
        .filter(|chapter| !chapter.is_empty())
        .or_else(|| {
            let study = result.studies.iter().find(|study| study.id == id)?;
            Some(study.chapters.first()?.id.as_str())
        })?;
    Some(((id.to_string(), chapter.to_string()), pgn.clone()))
}

fn removed_by(command: &StudyCommandFields) -> Option<(&str, Option<&str>)> {
    match command {
        StudyCommandFields::Remove { id } => Some((id, None)),
        StudyCommandFields::RemoveChapter { id, chapter_id } => Some((id, Some(chapter_id))),
        _ => None,
    }
}

fn forget_removed<V>(kept: &mut HashMap<(String, String), V>, study: &str, chapter: Option<&str>) {
    kept.retain(|(id, at), _| id != study || chapter.is_some_and(|chapter| chapter != at));
}

struct Saving {
    send: SendCommand,
    unsaved: HashMap<(String, String), (StudyCommand, String)>,
    bases: Bases,
    in_doubt: HashMap<(String, String), Vec<String>>,
    answers: mpsc::UnboundedSender<Result<StudyCommandResult, CoreError>>,
}

type SendCommand = Box<
    dyn Fn(
            calls::StudyCommand,
        )
            -> std::pin::Pin<Box<dyn Future<Output = Result<StudyCommandResult, CoreError>> + Send>>
        + Send,
>;

impl Saving {
    async fn send_over(
        &mut self,
        command: &StudyCommand,
        based_on: Option<String>,
    ) -> Result<StudyCommandResult, CoreError> {
        let based_on = based_on
            .map(kchess_contracts::check::ChapterPgn::new)
            .transpose()?;
        (self.send)(calls::StudyCommand {
            command: command.clone(),
            incremental: Some(true),
            based_on,
        })
        .await
    }

    async fn run(
        &mut self,
        command: StudyCommand,
        reply: Option<oneshot::Sender<Result<StudyCommandResult, CoreError>>>,
    ) {
        let key = existing_chapter_saved(&command);
        let base = key.as_ref().and_then(|key| self.bases.get(key).cloned());
        let mut result = self.send_over(&command, base.clone()).await;
        if base.is_some() {
            let in_doubt = key.as_ref().and_then(|key| self.in_doubt.get(key));
            for written in in_doubt.cloned().unwrap_or_default().into_iter().rev() {
                if !result.as_ref().is_err_and(is_stale) {
                    break;
                }
                result = self.send_over(&command, Some(written)).await;
            }
        }
        if let Some(key) = &key
            && let StudyCommandFields::Save { pgn, .. } = &*command
        {
            match &result {
                Err(cause) if cause.may_have_been_done() => {
                    // gpui-lints: allow(unlogged_failure) logged below, with its command
                    self.in_doubt
                        .entry(key.clone())
                        .or_default()
                        .push(pgn.clone());
                }
                Err(cause) if !is_stale(cause) => {}
                _ => {
                    self.in_doubt.remove(key);
                }
            }
        }
        let result = result.inspect_err(|cause| {
            let op = command.op();
            crate::log::write(
                Level::Warn,
                "studies",
                &format!("saving the study library failed: {op} {}", cause.message),
            );
        });
        if let Some(key) = key {
            match &result {
                Err(cause) if !is_stale(cause) => {
                    // gpui-lints: allow(unlogged_failure) logged above, with its command
                    let cause = cause.message.clone();
                    self.unsaved.insert(key, (command.clone(), cause));
                }
                _ => {
                    self.unsaved.remove(&key);
                }
            }
        }
        if result.is_ok()
            && let Some((study, chapter)) = removed_by(&command)
        {
            forget_removed(&mut self.unsaved, study, chapter);
            forget_removed(&mut self.bases, study, chapter);
            forget_removed(&mut self.in_doubt, study, chapter);
        }
        if let Ok(result) = &result
            && let Some((key, pgn)) = written_chapter(&command, result)
        {
            self.bases.insert(key, pgn);
        }
        if let Some(reply) = reply {
            let _ = reply.send(result.clone());
        }
        let _ = self.answers.unbounded_send(result);
    }
}

impl Store for Saving {
    type Write = Write;

    async fn write(&mut self, write: Write) {
        match write {
            Write::Command { command, reply } => self.run(command, reply).await,
            Write::Track { key, pgn } => {
                self.unsaved.remove(&key);
                self.in_doubt.remove(&key);
                match pgn {
                    Some(pgn) => self.bases.insert(key, pgn),
                    None => self.bases.remove(&key),
                };
            }
        }
    }

    async fn flush(&mut self, retry: bool) -> Saved {
        if retry {
            let again: Vec<StudyCommand> = self
                .unsaved
                .drain()
                .map(|(_, (command, _))| command)
                .collect();
            for command in again {
                self.run(command, None).await;
            }
        }
        match self.unsaved.values().next() {
            Some((_, cause)) => Err(text::services::a_study_could_not_be_saved(cause)),
            None => Ok(()),
        }
    }
}

fn show_answers(
    entity: &Entity<StudyLibrary>,
    mut answered: mpsc::UnboundedReceiver<Result<StudyCommandResult, CoreError>>,
    cx: &mut App,
) {
    let entity = entity.downgrade();
    cx.spawn(async move |cx| {
        while let Some(answer) = answered.next().await {
            entity
                .update(cx, |this, cx| {
                    match answer {
                        Ok(result) => {
                            this.apply(&result, cx);
                            this.reads.edited();
                            this.error = None;
                        }
                        Err(cause) => {
                            this.error = Some(crate::loading::failed("studies", &cause));
                            this.reload(cx);
                        }
                    }
                    cx.notify();
                })
                .ok();
        }
    })
    .detach();
}

pub fn chapter_items(study: &Study) -> Vec<(String, String)> {
    study
        .chapters
        .iter()
        .enumerate()
        .map(|(index, chapter)| {
            (
                chapter.id.clone(),
                format!("{}. {}", index + 1, chapter.name),
            )
        })
        .collect()
}

pub fn document_pgn(study: &Study) -> String {
    let chapters: Vec<(&str, &str)> = study
        .chapters
        .iter()
        .map(|chapter| (chapter.name.as_str(), chapter.pgn.as_str()))
        .collect();
    kchess_domain::pgn::study_document_pgn(&chapters).unwrap_or_default()
}

impl StudyLibrary {
    pub fn items(&self) -> &[Study] {
        &self.items
    }

    pub fn shared_items(&self) -> Rc<Vec<Study>> {
        self.items.clone()
    }

    pub fn study(&self, id: &str) -> Option<&Study> {
        self.items.iter().find(|study| study.id == id)
    }

    pub fn track(&self, study: &str, chapter: &str) {
        let pgn = self
            .study(study)
            .and_then(|study| study.chapter(chapter))
            .map(|chapter| chapter.pgn.clone());
        let key = (study.to_string(), chapter.to_string());
        self.writes.send(Write::Track { key, pgn });
    }

    pub fn fresh_name(&self, base: &str) -> String {
        (1..)
            .map(|n| {
                if n == 1 {
                    base.to_string()
                } else {
                    format!("{base} {n}")
                }
            })
            .find(|name| !self.items.iter().any(|study| study.name == *name))
            .unwrap_or_else(|| base.to_string())
    }

    pub fn command(
        &self,
        command: StudyCommandFields,
    ) -> impl std::future::Future<Output = Result<StudyCommandResult, kchess_contracts::said::Said>>
    + 'static
    + use<> {
        let answer = self.command_answer(command);
        async move { answer.await.map_err(|cause| cause.said) }
    }

    pub fn command_answer(
        &self,
        command: StudyCommandFields,
    ) -> impl std::future::Future<Output = Result<StudyCommandResult, CoreError>> + 'static + use<>
    {
        let (reply, answer) = oneshot::channel();
        let refused = match StudyCommand::new(command) {
            Ok(command) => {
                let sent = self.writes.send(Write::Command {
                    command,
                    reply: Some(reply),
                });
                (!sent).then(|| CoreError::new(CLOSED))
            }
            Err(refused) => Some(refused),
        };
        async move {
            if let Some(refused) = refused {
                return Err(refused);
            }
            answer.await.unwrap_or_else(|_| Err(CoreError::new(CLOSED)))
        }
    }

    pub(crate) fn flushed(&self) -> BoxedSave {
        self.writes.flushed()
    }

    pub fn apply(&mut self, result: &StudyCommandResult, cx: &mut Context<Self>) {
        cx.notify();
        let studies = result.studies.clone();
        let Some(order) = &result.order else {
            self.items = Rc::new(studies);
            return;
        };
        let items = Rc::make_mut(&mut self.items);
        let mut by_id: HashMap<String, Study> = HashMap::new();
        for study in items.drain(..).chain(studies) {
            by_id.insert(study.id.clone(), study);
        }
        *items = order.iter().filter_map(|id| by_id.remove(id)).collect();
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let read = self.reads.start();
        let sent = self.writes.written();
        cx.spawn(async move |this, cx| {
            let _ = sent.await;
            let Ok(library) = this.update(cx, |_, cx| {
                cx.global::<AppCore>().request(calls::Studies {})
            }) else {
                return;
            };
            if let Some(items) = library.await.warn_on_err() {
                this.update(cx, |this, cx| match this.reads.answer(read) {
                    Answer::Show => {
                        this.items = Rc::new(items);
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

pub fn run(
    command: StudyCommandFields,
    window: &mut gpui_kit::Window,
    cx: &mut App,
    then: impl FnOnce(StudyCommandResult, &mut gpui_kit::Window, &mut App) + 'static,
) {
    let library = cx.global::<StudyHandle>().0.clone();
    let answer = library.read(cx).command(command);
    window
        .spawn(cx, async move |cx| {
            let result = answer.await;
            cx.update(|window, cx| match result {
                Ok(result) => {
                    library.update(cx, |library, cx| library.apply(&result, cx));
                    then(result, window, cx);
                }
                Err(cause) => crate::notifications::error(None, text::said(&cause), window, cx),
            })
            .ok();
        })
        .detach();
}

pub fn ask_name(
    title: kchess_ui::text::Message,
    current: &str,
    confirm: kchess_ui::text::Message,
    window: &mut gpui_kit::Window,
    cx: &mut App,
    command: impl Fn(String) -> StudyCommandFields + 'static,
) {
    use gpui_kit::component::WindowExt as _;
    let library = cx.global::<StudyHandle>().0.clone();
    kchess_ui::name_dialog::NameDialog::open(
        title,
        current,
        confirm,
        window,
        cx,
        move |name, dialog, window, cx| {
            let answer = library.read(cx).command(command(name));
            let library = library.clone();
            window
                .spawn(cx, async move |cx| {
                    let result = answer.await;
                    cx.update(|window, cx| match result {
                        Ok(result) => {
                            library.update(cx, |library, cx| library.apply(&result, cx));
                            window.close_dialog(cx);
                        }
                        Err(cause) => dialog.update(cx, |dialog, cx| {
                            dialog.fail(kchess_ui::text::said(&cause), cx)
                        }),
                    })
                    .ok();
                })
                .detach();
        },
    );
}

#[cfg(test)]
mod tests {
    use super::{Bases, CLOSED, Saving, StudyLibrary, Write};
    use crate::writer::{Queued, Writer, write_in_order};
    use futures::channel::mpsc;
    use futures::executor::LocalPool;
    use futures::task::LocalSpawnExt as _;
    use kchess_contracts::types::{Study, StudyChapter, StudyCommandFields, StudyCommandResult};
    use kchess_contracts::{CoreError, ErrorKind};
    use std::collections::HashMap;
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};

    fn refusing_library(
        pool: &LocalPool,
        refuse: &Arc<Mutex<bool>>,
        saved: &Arc<Mutex<Vec<String>>>,
    ) -> StudyLibrary {
        let (refuse, saved) = (Arc::clone(refuse), Arc::clone(saved));
        let (answers, _answered) = mpsc::unbounded();
        let saving = Saving {
            send: Box::new(move |call| {
                let result = if *refuse.lock().unwrap() {
                    Err(CoreError::new(kchess_contracts::said::Said::data(
                        "disk full",
                    )))
                } else {
                    if let StudyCommandFields::Save { pgn, .. } = &*call.command {
                        saved.lock().unwrap().push(pgn.clone());
                    }
                    Ok(StudyCommandResult::default())
                };
                Box::pin(async move { result })
            }),
            unsaved: HashMap::new(),
            bases: Bases::new(),
            in_doubt: HashMap::new(),
            answers,
        };
        let (writes, queue) = Writer::queued(CLOSED.as_str());
        pool.spawner()
            .spawn_local(write_in_order(saving, queue))
            .unwrap();
        StudyLibrary {
            items: Rc::new(vec![study("a", "A", &[("c", "C", "1. d4 *")])]),
            error: None,
            writes,
            reads: Default::default(),
        }
    }

    #[test]
    fn a_refused_chapter_save_is_sent_again_before_quitting() {
        let mut pool = LocalPool::new();
        let (refuse, saved) = (Arc::new(Mutex::new(true)), Arc::default());
        let library = refusing_library(&pool, &refuse, &saved);
        let save = library.command(chapter_save(Some("a"), Some("c"), "1. e4 *"));
        assert_eq!(
            pool.run_until(save),
            Err(kchess_contracts::said::Said::data("disk full"))
        );
        assert!(pool.run_until(library.writes.written()).is_err());
        let quit = pool.run_until(library.flushed());
        assert!(quit.unwrap_err().contains("disk full"));

        *refuse.lock().unwrap() = false;
        assert_eq!(pool.run_until(library.flushed()), Ok(()));
        assert_eq!(*saved.lock().unwrap(), ["1. e4 *"]);
        assert_eq!(pool.run_until(library.flushed()), Ok(()));
        assert_eq!(saved.lock().unwrap().len(), 1);
    }

    #[test]
    fn an_edit_after_a_save_whose_answer_was_lost_is_not_refused() {
        for committed in [true, false] {
            let mut pool = LocalPool::new();
            let stored = Arc::new(Mutex::new("1. d4 *".to_string()));
            let lost = Arc::new(Mutex::new(true));
            let (answers, _answered) = mpsc::unbounded();
            let saving = Saving {
                send: Box::new({
                    let (stored, lost) = (Arc::clone(&stored), Arc::clone(&lost));
                    move |call| {
                        let StudyCommandFields::Save { pgn, .. } = &*call.command else {
                            panic!("a save");
                        };
                        let losing = *lost.lock().unwrap();
                        let mut stored = stored.lock().unwrap();
                        let base = call.based_on.as_ref().expect("a base").as_str().to_string();
                        let result = if base != *stored && pgn != &*stored {
                            Err(CoreError::new(kchess_contracts::said::READ)
                                .with_kind(ErrorKind::Conflict))
                        } else {
                            if committed || !losing {
                                stored.clone_from(pgn);
                            }
                            if losing {
                                Err(CoreError::new(kchess_contracts::said::READ)
                                    .with_kind(ErrorKind::Offline))
                            } else {
                                Ok(StudyCommandResult::default())
                            }
                        };
                        Box::pin(async move { result })
                    }
                }),
                unsaved: HashMap::new(),
                bases: Bases::new(),
                in_doubt: HashMap::new(),
                answers,
            };
            let (writes, queue) = Writer::queued(CLOSED.as_str());
            pool.spawner()
                .spawn_local(write_in_order(saving, queue))
                .unwrap();
            let library = StudyLibrary {
                items: Rc::new(vec![study("a", "A", &[("c", "C", "1. d4 *")])]),
                error: None,
                writes,
                reads: Default::default(),
            };
            library.track("a", "c");
            let save = |pgn: &str| library.command(chapter_save(Some("a"), Some("c"), pgn));
            for pgn in ["1. d4 d5 *", "1. d4 d5 2. c4 *"] {
                assert!(pool.run_until(save(pgn)).is_err());
            }
            *lost.lock().unwrap() = false;
            assert!(
                pool.run_until(save("1. d4 d5 2. c4 e6 *")).is_ok(),
                "{committed}"
            );
            assert_eq!(*stored.lock().unwrap(), "1. d4 d5 2. c4 e6 *");
            *stored.lock().unwrap() = "1. e4 *".into();
            let refused = pool.run_until(save("1. d4 *"));
            assert!(
                refused.is_err(),
                "another window's edit is still a conflict"
            );
            assert_eq!(*stored.lock().unwrap(), "1. e4 *");
        }
    }

    #[test]
    fn a_refused_save_of_a_chapter_taken_again_is_not_sent() {
        let mut pool = LocalPool::new();
        let (refuse, saved) = (Arc::new(Mutex::new(true)), Arc::default());
        let library = refusing_library(&pool, &refuse, &saved);
        let save = library.command(chapter_save(Some("a"), Some("c"), "1. e4 *"));
        assert!(pool.run_until(save).is_err());
        library.track("a", "c");
        *refuse.lock().unwrap() = false;
        assert_eq!(pool.run_until(library.flushed()), Ok(()));
        assert!(saved.lock().unwrap().is_empty());
    }

    fn study(id: &str, name: &str, chapters: &[(&str, &str, &str)]) -> Study {
        let chapters: Vec<StudyChapter> = chapters
            .iter()
            .map(|(id, name, pgn)| StudyChapter {
                id: id.to_string(),
                name: name.to_string(),
                pgn: pgn.to_string(),
            })
            .collect();
        Study {
            id: id.into(),
            name: name.into(),
            pgn: chapters.first().map(|c| c.pgn.clone()).unwrap_or_default(),
            chapters,
            updated_at: 0.into(),
            cloud: None,
        }
    }

    fn chapter_save(id: Option<&str>, chapter: Option<&str>, pgn: &str) -> StudyCommandFields {
        StudyCommandFields::Save {
            name: "A".into(),
            pgn: pgn.into(),
            id: id.map(str::to_string),
            chapter_id: chapter.map(str::to_string),
        }
    }

    #[test]
    fn a_reopened_chapter_takes_its_base_after_the_saves_queued_before() {
        let (writes, mut queue) = Writer::queued(CLOSED.as_str());
        let library = StudyLibrary {
            items: Rc::new(vec![study("a", "A", &[("c", "C", "1. d4 *")])]),
            error: None,
            writes,
            reads: Default::default(),
        };
        let save = chapter_save(Some("a"), Some("c"), "1. e4 e5 *");
        drop(library.command(save.clone()));
        library.track("a", "c");
        let Ok(Queued::Write(Write::Command { command, .. })) = queue.try_recv() else {
            panic!("the save comes first");
        };
        assert_eq!(*command, save);
        let Ok(Queued::Write(Write::Track { key, pgn })) = queue.try_recv() else {
            panic!("then the new base");
        };
        assert_eq!(key, ("a".to_string(), "c".to_string()));
        assert_eq!(pgn.as_deref(), Some("1. d4 *"));
    }
}
