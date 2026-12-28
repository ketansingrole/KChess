use super::Action;
use kchess_contracts::types::LichessStudyCopy;
use kchess_ui_board::analysis::Shown;
use kchess_ui_nav::page::PageView as _;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use gpui_kit::Pixels;
use gpui_kit::component::WindowExt as _;
use kchess_contracts::CoreError;
use kchess_contracts::calls;
use kchess_contracts::types::{
    AppData, ChapterInput, Library, LichessStudy, LichessStudyDownload, ProfileArea, Reply, Study,
    StudyChapter, StudyCloud, StudyCommandFields, StudyCommandResult, StudyExport,
};
use kchess_ui_board::analysis::Open;
use kchess_ui_board::testing::{PageWindow, RecordingBoard, Started};

use super::StudiesPage;

const ALICE: &str = "alice";

const WORLD: &str =
    "[Event \"World Championship\"]\n[White \"Carlsen\"]\n[Black \"Nepomniachtchi\"]\n\n1. e4 e5 *";
const CLUB: &str = "[Event \"Club night\"]\n[White \"Smith\"]\n[Black \"Jones\"]\n\n1. d4 d5 *";
const NAJDORF: &str = "1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 a6 *";

fn study(id: &str, name: &str, pgn: &str, updated_at: u64) -> Study {
    Study {
        id: id.into(),
        name: name.into(),
        pgn: pgn.into(),
        chapters: vec![StudyChapter {
            id: format!("{id}-c1"),
            name: name.into(),
            pgn: pgn.into(),
        }],
        updated_at: updated_at.into(),
        cloud: None,
    }
}

fn cloud_copy(id: &str, name: &str, account: &str, remote: &str) -> Study {
    Study {
        cloud: Some(StudyCloud {
            account: account.into(),
            id: remote.into(),
            downloaded_pgn: NAJDORF.into(),
            structure_changed: false,
            downloaded_at: None,
            lichess_modified: None,
        }),
        ..study(id, name, NAJDORF, 5)
    }
}

fn three() -> Vec<Study> {
    vec![
        study("club", "Club games", CLUB, 2),
        study("world", "Game 6", WORLD, 3),
        study("najdorf", "Najdorf", NAJDORF, 1),
    ]
}

fn lichess_study(id: &str, name: &str) -> LichessStudy {
    LichessStudy {
        id: id.into(),
        name: name.into(),
        updated_at: 0,
    }
}

#[derive(Clone, Default)]
struct Core {
    studies: Arc<Mutex<Vec<Study>>>,
    commands: Arc<Mutex<Vec<StudyCommandFields>>>,
    accounts: Arc<Mutex<Vec<String>>>,
    made: Arc<Mutex<u64>>,
    conflict: Arc<Mutex<bool>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("the core's state")
}

impl Core {
    fn make(&self, name: &str, chapters: Vec<ChapterInput>, cloud: Option<StudyCloud>) -> Study {
        let mut made = lock(&self.made);
        *made += 1;
        let id = format!("made-{made}");
        let chapters: Vec<StudyChapter> = chapters
            .into_iter()
            .enumerate()
            .map(|(index, chapter)| StudyChapter {
                id: format!("{id}-c{}", index + 1),
                name: chapter.name,
                pgn: chapter.pgn,
            })
            .collect();
        Study {
            id,
            name: name.into(),
            pgn: chapters
                .first()
                .map(|chapter| chapter.pgn.clone())
                .unwrap_or_default(),
            chapters,
            updated_at: (100 + *made).into(),
            cloud,
        }
    }

    fn command(&self, command: StudyCommandFields) -> Result<StudyCommandResult, CoreError> {
        lock(&self.commands).push(command.clone());
        let mut result = StudyCommandResult::default();
        let mut studies = lock(&self.studies).clone();
        let at = |studies: &[Study], id: &str| {
            studies
                .iter()
                .position(|study| study.id == id)
                .ok_or_else(|| CoreError::new(kchess_contracts::said::Said::data("No such study")))
        };
        match command {
            StudyCommandFields::Rename { id, name } => {
                let index = at(&studies, &id)?;
                studies[index].name = name;
                result.id = Some(id);
            }
            StudyCommandFields::Remove { id } => {
                let index = at(&studies, &id)?;
                result.removed = Some(studies.remove(index));
            }
            StudyCommandFields::Restore { study } => {
                result.id = Some(study.id.clone());
                studies.push(study);
            }
            StudyCommandFields::Duplicate { id } => {
                let original = studies[at(&studies, &id)?].clone();
                let chapters = original
                    .chapters
                    .iter()
                    .map(|chapter| ChapterInput {
                        name: chapter.name.clone(),
                        pgn: chapter.pgn.clone(),
                    })
                    .collect();
                let copy = self.make(&format!("{} (copy)", original.name), chapters, None);
                result.id = Some(copy.id.clone());
                studies.push(copy);
            }
            StudyCommandFields::SaveChapters {
                name,
                chapters,
                id: None,
            } => {
                let made = self.make(&name, chapters, None);
                result.id = Some(made.id.clone());
                studies.push(made);
            }
            StudyCommandFields::Offline {
                account,
                remote,
                chapters,
                modified,
            } => {
                let cloud = StudyCloud {
                    account: account.clone(),
                    id: remote.id.clone(),
                    downloaded_pgn: chapters
                        .iter()
                        .map(|chapter| chapter.pgn.as_str())
                        .collect::<Vec<_>>()
                        .join("\n\n"),
                    structure_changed: false,
                    downloaded_at: None,
                    lichess_modified: modified,
                };
                let kept = studies.iter().position(|study| {
                    study
                        .cloud
                        .as_ref()
                        .is_some_and(|cloud| cloud.id == remote.id && cloud.account == account)
                });
                match kept {
                    Some(index) if !*lock(&self.conflict) => {
                        let made = self.make(&remote.name, chapters, Some(cloud));
                        result.id = Some(studies[index].id.clone());
                        studies[index] = Study {
                            id: studies[index].id.clone(),
                            ..made
                        };
                    }
                    Some(_) => {
                        let made = self.make(&remote.name, chapters, Some(cloud));
                        result.id = Some(made.id.clone());
                        result.conflict = Some(true);
                        studies.push(made);
                    }
                    None => {
                        let made = self.make(&remote.name, chapters, Some(cloud));
                        result.id = Some(made.id.clone());
                        studies.push(made);
                    }
                }
            }
            StudyCommandFields::MarkCloud {
                id,
                account,
                remote_id,
                baseline,
                ..
            } => {
                let index = at(&studies, &id)?;
                studies[index].cloud = Some(StudyCloud {
                    account,
                    id: remote_id,
                    downloaded_pgn: baseline,
                    structure_changed: false,
                    downloaded_at: None,
                    lichess_modified: None,
                });
                result.id = Some(id);
            }
            other => {
                return Err(CoreError::new(kchess_contracts::said::Said::data(format!(
                    "{} is not scripted",
                    other.op()
                ))));
            }
        }
        result.studies = studies.clone();
        *lock(&self.studies) = studies;
        Ok(result)
    }

    fn app_data(&self) -> AppData {
        kchess_ui_app::fixtures::signed_in(&lock(&self.accounts))
    }

    fn commands(&self) -> Vec<StudyCommandFields> {
        lock(&self.commands).clone()
    }

    fn study(&self, id: &str) -> Option<Study> {
        lock(&self.studies)
            .iter()
            .find(|study| study.id == id)
            .cloned()
    }
}

struct Studies {
    driver: PageWindow<StudiesPage>,
    board: RecordingBoard,
    core: Core,
}

impl Studies {
    fn listed(&mut self) -> Vec<String> {
        self.drawn(|window, _| {
            use gpui_kit::test::TestQueryExt as _;
            window
                .elements()
                .iter()
                .filter_map(|element| element.label()?.strip_prefix("Actions for "))
                .map(str::to_string)
                .collect()
        })
    }

    fn dialog_open(&mut self) -> bool {
        self.in_window(|window, cx| window.has_active_dialog(cx))
    }

    fn notifications(&mut self) -> usize {
        self.in_window(|window, cx| window.notifications(cx).len())
    }

    fn after_animations(&mut self) {
        self.wait(Duration::from_secs(1));
    }

    fn choose_in_menu(&mut self, study: &str, item: &str) {
        self.click_label(&format!("Actions for {study}"));
        self.click_label(item);
    }

    fn import(&mut self, pgn: &str, name: Option<&str>) {
        let from = if self.shows("empty-import") {
            "empty-import"
        } else {
            "import-pgn"
        };
        self.click(from);
        self.after_animations();
        if let Some(name) = name {
            self.click_label("Study name");
            self.type_text(name);
        }
        self.click_label("PGN");
        self.type_text(pgn);
    }

    fn status(&mut self) -> Option<String> {
        self.label("lichess-studies-status")
    }

    fn show_lichess_tab(&mut self) {
        self.click(("studies-tabs", 1usize));
    }

    fn script(&self) -> kchess_ui_app::scripted::Script {
        self.script.clone()
    }
}

impl std::ops::Deref for Studies {
    type Target = PageWindow<StudiesPage>;

    fn deref(&self) -> &Self::Target {
        &self.driver
    }
}

impl std::ops::DerefMut for Studies {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.driver
    }
}

fn size() -> gpui_kit::Size<Pixels> {
    gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(1000.))
}

fn open(cx: &mut gpui_kit::TestAppContext, studies: Vec<Study>, accounts: &[&str]) -> Studies {
    open_with(cx, studies, accounts, None)
}

fn open_with(
    cx: &mut gpui_kit::TestAppContext,
    studies: Vec<Study>,
    accounts: &[&str],
    error: Option<&str>,
) -> Studies {
    let (mut app, script) = Started::scripted(cx);
    let core = Core::default();
    *lock(&core.studies) = studies.clone();
    *lock(&core.accounts) = accounts.iter().map(|name| name.to_string()).collect();
    let (commanded, read, listed) = (core.clone(), core.clone(), core.clone());
    script
        .on::<calls::StudyCommand>(move |call| commanded.command(call.command.into_inner()))
        .on::<calls::Studies>(move |_| Ok(lock(&read.studies).clone()))
        .on::<calls::LoadData>(move |_| Ok(listed.app_data()))
        .answer::<calls::SetViewPreference>(())
        .answer::<calls::LichessStudies>(Reply::Done(Vec::new()));
    let library = Library {
        studies,
        study_error: error.map(kchess_contracts::said::Said::data),
        ..Default::default()
    };
    let board = app.with_window(|_, cx| {
        let board = RecordingBoard::install(cx);
        crate::studies::init(&library, cx);
        script.changed_elsewhere(cx, vec![ProfileArea::Accounts]);
        board
    });
    app.cx().run_until_parked();
    let driver = PageWindow::open(app, script, size(), StudiesPage::new);
    let mut page = Studies {
        driver,
        board,
        core,
    };
    page.show();
    page
}

fn last_made(page: &Studies) -> Study {
    let made = *lock(&page.core.made);
    page.core
        .study(&format!("made-{made}"))
        .expect("the study made")
}

#[gpui_kit::test]
fn save_pgn_writes_the_study_where_chosen(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, three(), &[]);
    let folder = tempfile::tempdir().expect("a folder");
    let chosen = folder.path().join("world.pgn");
    let path = chosen.clone();
    page.choose_in_menu("Game 6", "Save PGN…");
    page.app
        .cx()
        .simulate_new_path_selection(move |_| Some(path));
    page.settle();
    let written = std::fs::read_to_string(&chosen).expect("the file written");
    assert_eq!(written, crate::studies::document_pgn(&three()[1]));
    let saved = page.notifications();
    assert!(saved > 0);

    page.choose_in_menu("Najdorf", "Save PGN…");
    page.app.cx().simulate_new_path_selection(|_| None);
    page.settle();
    assert_eq!(page.notifications(), saved, "nothing said when cancelled");
    assert_eq!(
        std::fs::read_dir(folder.path())
            .expect("the folder")
            .count(),
        1
    );

    let nowhere = folder.path().join("missing").join("najdorf.pgn");
    page.choose_in_menu("Najdorf", "Save PGN…");
    page.app
        .cx()
        .simulate_new_path_selection(move |_| Some(nowhere));
    page.settle();
    assert_eq!(page.notifications(), saved + 1, "why it was not saved");
    assert!(!folder.path().join("missing").exists());
}

#[gpui_kit::test]
fn save_pdf_writes_the_study_where_chosen(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, three(), &[]);
    let folder = tempfile::tempdir().expect("a folder");
    let chosen = folder.path().join("najdorf.pdf");
    let path = chosen.clone();
    page.choose_in_menu("Najdorf", "Save PDF…");
    page.settle();
    page.app
        .cx()
        .simulate_new_path_selection(move |_| Some(path));
    page.settle();
    let written = std::fs::read(&chosen).expect("the file written");
    assert!(written.starts_with(b"%PDF-"));
    assert_eq!(page.notifications(), 1);
}

#[gpui_kit::test]
fn a_pasted_pgn_becomes_a_study_named_by_its_players(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new(), &[]);
    page.click("empty-import");
    page.after_animations();
    assert_eq!(page.disabled("import-run"), Some(true), "nothing to import");
    page.click_label("PGN");
    page.type_text(&format!("{WORLD}\n\n{CLUB}"));
    assert!(page.enabled("import-run"));
    page.click("import-run");
    page.after_animations();
    assert!(!page.dialog_open(), "the dialog closed");
    let Some(StudyCommandFields::SaveChapters { name, chapters, id }) = page.core.commands().pop()
    else {
        panic!("a study saved");
    };
    assert_eq!(name, "Carlsen – Nepomniachtchi");
    assert_eq!(id, None);
    let names: Vec<&str> = chapters
        .iter()
        .map(|chapter| chapter.name.as_str())
        .collect();
    assert_eq!(names, ["Chapter 1", "Chapter 2"]);
    assert!(chapters[1].pgn.contains("Smith"));
    assert_eq!(page.listed(), ["Carlsen – Nepomniachtchi"]);
    page.click("open-imported");
    assert_eq!(*page.board.opened(), [Open::Study(last_made(&page).id)]);
}

#[gpui_kit::test]
fn an_import_clicked_twice_is_saved_once(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new(), &[]);
    page.import(NAJDORF, Some("Najdorf"));
    let held = page.script.hold::<calls::StudyCommand>();
    page.click("import-run");
    assert_eq!(page.disabled("import-run"), Some(true), "saving");
    page.click("import-run");
    held.release();
    page.after_animations();
    let saves = page
        .core
        .commands()
        .into_iter()
        .filter(|command| matches!(command, StudyCommandFields::SaveChapters { .. }))
        .count();
    assert_eq!(saves, 1);
    assert_eq!(page.listed(), ["Najdorf"]);
    assert!(!page.dialog_open());
}

type Sent = Arc<Mutex<Vec<(String, String, String, String)>>>;

fn lichess_takes_uploads(page: &Studies, remote: &str) -> Sent {
    lichess_answers_uploads(
        page,
        StudyExport {
            id: remote.to_string(),
            unfinished: None,
        },
    )
}

fn lichess_answers_uploads(page: &Studies, export: StudyExport) -> Sent {
    let sent = Sent::default();
    let exported = sent.clone();
    page.script
        .on::<calls::ExportToLichessStudy>(move |call| {
            lock(&exported).push((
                call.account.into_string(),
                call.study_id.into_string(),
                call.name.into_string(),
                call.pgn.into_string(),
            ));
            Ok(Reply::Done(export.clone()))
        })
        .answer::<calls::LichessStudyChapters>(Reply::Done(LichessStudyDownload {
            chapters: vec![ChapterInput {
                name: "Najdorf".into(),
                pgn: NAJDORF.into(),
            }],
            modified: None,
        }));
    sent
}

#[gpui_kit::test]
fn a_study_is_uploaded_as_a_new_lichess_study(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, three(), &[ALICE]);
    let sent = lichess_takes_uploads(&page, "newid123");
    page.board.save_with(Some(Ok(())));
    let before = page.notifications();
    page.click("upload-najdorf");
    assert_eq!(page.board.saves(), 1, "the board's edits saved first");
    let sent = lock(&sent).clone();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, ALICE);
    assert_eq!(sent[0].1, "", "a new study");
    assert_eq!(sent[0].2, "Najdorf");
    assert!(sent[0].3.contains("Nxd4"));
    let cloud = page
        .core
        .study("najdorf")
        .and_then(|study| study.cloud)
        .expect("linked to the study uploaded");
    assert_eq!(
        (cloud.account.as_str(), cloud.id.as_str()),
        (ALICE, "newid123")
    );
    assert_eq!(page.notifications(), before + 1, "Study uploaded");
    assert!(page.read(|page| page.uploading.is_none()));
    assert_eq!(
        page.label("upload-najdorf").as_deref(),
        Some("Upload changes")
    );
}

#[gpui_kit::test]
fn a_study_lichess_made_but_did_not_fill_is_linked_so_uploading_again_finishes_it(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut page = open(cx, three(), &[ALICE]);
    let unfinished = kchess_contracts::said::lichess_holds_only_of_chapters_upload_again(
        "0".to_string(),
        "1".to_string(),
    );
    let sent = lichess_answers_uploads(
        &page,
        StudyExport {
            id: "newid123".into(),
            unfinished: Some(unfinished),
        },
    );
    page.board.save_with(Some(Ok(())));
    page.click("upload-najdorf");
    assert_eq!(lock(&sent).len(), 1);
    let cloud = page
        .core
        .study("najdorf")
        .and_then(|study| study.cloud)
        .expect("linked to the study Lichess made");
    assert_eq!(cloud.id, "newid123");
    assert_eq!(
        cloud.downloaded_pgn, "",
        "linked before anything is read back"
    );
    assert_eq!(page.script.count::<calls::LichessStudyChapters>(), 0);
    assert!(page.read(|page| page.uploading.is_none()));

    let resumed = Arc::new(Mutex::new(Vec::new()));
    let seen = resumed.clone();
    page.script.on::<calls::SyncLichessStudy>(move |call| {
        let request = call.request.into_inner();
        lock(&seen).push((request.study_id, request.baseline));
        Ok(Reply::Done(vec![ChapterInput {
            name: "Najdorf".into(),
            pgn: NAJDORF.into(),
        }]))
    });
    page.board.save_with(Some(Ok(())));
    page.click("upload-najdorf");
    assert_eq!(lock(&sent).len(), 1, "no second study made");
    assert_eq!(*lock(&resumed), [("newid123".to_string(), String::new())]);
    let cloud = page
        .core
        .study("najdorf")
        .and_then(|study| study.cloud)
        .expect("still linked");
    assert_eq!(cloud.downloaded_pgn, NAJDORF);
}

#[gpui_kit::test]
fn a_study_uploaded_but_not_read_back_is_linked_so_uploading_again_makes_no_second_one(
    cx: &mut gpui_kit::TestAppContext,
) {
    for unread in [
        Err(CoreError::new(kchess_contracts::said::Said::data(
            "Could not reach Lichess",
        ))),
        Ok(Reply::NeedsReconnect),
    ] {
        let mut page = open(cx, three(), &[ALICE]);
        let sent = lichess_takes_uploads(&page, "newid123");
        page.script
            .on::<calls::LichessStudyChapters>(move |_| unread.clone());
        page.script
            .answer::<calls::SyncLichessStudy>(Reply::Done(vec![ChapterInput {
                name: "Najdorf".into(),
                pgn: NAJDORF.into(),
            }]));
        page.board.save_with(Some(Ok(())));
        page.click("upload-najdorf");
        let cloud = page
            .core
            .study("najdorf")
            .and_then(|study| study.cloud)
            .expect("linked to the study Lichess holds");
        assert_eq!(
            (cloud.id.as_str(), cloud.downloaded_pgn.as_str()),
            ("newid123", "")
        );
        assert!(page.read(|page| page.uploading.is_none()));

        page.board.save_with(Some(Ok(())));
        page.click("upload-najdorf");
        assert_eq!(lock(&sent).len(), 1, "no second study made");
        assert_eq!(page.script.count::<calls::SyncLichessStudy>(), 1);
    }
}

#[gpui_kit::test]
fn sending_again_after_lichess_made_an_empty_study_fills_that_study(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut page = open(cx, Vec::new(), &[ALICE]);
    page.board.show(Some(kchess_ui_board::analysis::Shown {
        study_id: String::new(),
        pgn: NAJDORF.into(),
        event: "Najdorf".into(),
    }));
    page.show_lichess_tab();
    let first = lichess_answers_uploads(
        &page,
        StudyExport {
            id: "made1234".into(),
            unfinished: Some(
                kchess_contracts::said::lichess_holds_only_of_chapters_upload_again(
                    "0".to_string(),
                    "1".to_string(),
                ),
            ),
        },
    );
    page.click("lichess-studies-send");
    assert_eq!(lock(&first)[0].1, "", "a new study asked for");

    let second = lichess_takes_uploads(&page, "made1234");
    page.click("lichess-studies-send");
    let sent: Vec<String> = lock(&second).iter().map(|sent| sent.1.clone()).collect();
    assert_eq!(sent, ["made1234"]);
    assert_eq!(
        page.status().as_deref(),
        Some("Added \u{201c}Najdorf\u{201d} as a chapter")
    );
}

#[gpui_kit::test]
fn download_latest_downloads_only_a_changed_study(cx: &mut gpui_kit::TestAppContext) {
    let mut copy = cloud_copy("copy", "Endgames", ALICE, "endgame1");
    if let Some(cloud) = copy.cloud.as_mut() {
        cloud.lichess_modified = Some(500.);
    }
    let mut page = open(cx, vec![copy], &[ALICE]);
    page.script
        .answer::<calls::LichessStudies>(Reply::Done(vec![lichess_study("endgame1", "Endgames")]))
        .answer::<calls::LichessStudyModified>(Reply::Done(Some(400.)))
        .answer::<calls::LichessStudyChapters>(Reply::Done(LichessStudyDownload {
            chapters: vec![ChapterInput {
                name: "Endgames".into(),
                pgn: CLUB.into(),
            }],
            modified: Some(900.),
        }));
    page.show_lichess_tab();
    assert_eq!(
        page.label("keep-endgame1").as_deref(),
        Some("Download latest")
    );
    page.click("keep-endgame1");
    assert_eq!(page.status().as_deref(), Some("Already up to date"));
    assert_eq!(page.script.count::<calls::LichessStudyChapters>(), 0);

    page.script
        .answer::<calls::LichessStudyModified>(Reply::Done(Some(900.)));
    page.board.save_with(Some(Ok(())));
    page.click("keep-endgame1");
    assert_eq!(page.board.saves(), 1, "the board's edits saved first");
    assert_eq!(page.status().as_deref(), Some("Study available offline"));
    assert_eq!(*page.board.opened(), [Open::StudyChanged("copy".into())]);
    let kept = page.core.study("copy").expect("the copy");
    assert_eq!(kept.pgn, CLUB);

    *lock(&page.core.conflict) = true;
    page.script
        .answer::<calls::LichessStudyModified>(Reply::Done(None));
    page.click("keep-endgame1");
    let status = page.status().expect("what happened");
    assert!(
        status.starts_with("Your offline edits were kept"),
        "{status}"
    );
    assert_eq!(lock(&page.core.studies).len(), 2);
}

mod rules {
    use super::super::{import_chapters, import_name};

    #[test]
    fn an_imported_study_is_named_by_its_players_else_its_event() {
        let named = |headers: &str| import_name(&format!("{headers}\n\n1. e4 *"));
        assert_eq!(
            named("[Event \"Club\"]\n[White \"?\"]\n[Black \"B\"]").as_deref(),
            Some("Club")
        );
        assert_eq!(
            named("[White \"A\"]\n[Black \"B\"]").as_deref(),
            Some("A – B")
        );
        assert_eq!(named("[Event \"?\"]"), None);
        assert_eq!(import_name("not a game"), None);
    }

    #[test]
    fn an_imported_study_is_named_in_every_language() {
        use kchess_ui::text::{Language, use_language_on_this_thread};
        for language in Language::CHOOSABLE {
            use_language_on_this_thread(Some(language));
            let players = import_name("[White \"A\"]\n[Black \"B\"]\n\n1. e4 *");
            let event = import_name("[Event \"Club\"]\n\n1. e4 *");
            use_language_on_this_thread(None);
            assert_eq!(players.as_deref(), Some("A – B"));
            assert_eq!(event.as_deref(), Some("Club"));
        }
    }

    #[test]
    fn an_import_names_its_chapters() {
        let text = "[Event \"Club\"]\n[White \"A\"]\n[Black \"B\"]\n[ChapterName \"Main\"]\n\n1. e4 e5 *\n\n[Event \"Club\"]\n\n1. d4 *";
        let chapters = import_chapters(text).unwrap();
        assert_eq!(chapters.len(), 2);
        assert_eq!(chapters[0].name, "Main");
        assert_eq!(chapters[1].name, "Chapter 2");
        assert_eq!(import_name(&chapters[0].pgn).as_deref(), Some("A – B"));
        assert!(import_chapters("").is_err());
        assert!(import_chapters(&"[Event \"?\"]\n\n1. e4 *\n\n".repeat(65)).is_err());
        assert!(import_chapters("[Variant \"Atomic\"]\n\n1. e4 d5 2. exd5 *").is_ok());
        assert_eq!(
            import_chapters("[Variant \"Bughouse\"]\n\n1. e4 d5 2. exd5 *"),
            Err(super::super::VARIANT_IMPORT)
        );
        assert!(import_chapters("[Variant \"Chess960\"]\n[FEN \"bbqnnrkr/pppppppp/8/8/8/8/PPPPPPPP/BBQNNRKR w HFhf - 0 1\"]\n\n1. e4 *").is_ok());
    }
}

fn showing(study_id: &str, pgn: &str) -> Option<Shown> {
    Some(Shown {
        study_id: study_id.into(),
        pgn: pgn.into(),
        event: String::new(),
    })
}

#[gpui_kit::test]
fn with_no_study_the_page_offers_to_make_or_import_one(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new(), &[]);
    assert!(page.shows("empty-new-study"));
    assert!(page.shows("empty-import"));
    assert!(
        !page.shows("import-pgn"),
        "the header's actions wait for a study"
    );
    assert!(!page.shows_label("Search studies"));
    assert!(!page.shows(("studies-tabs", 1usize)), "no account, no tabs");
    page.click("empty-new-study");
    assert_eq!(
        *page.board.opened(),
        [Open::NewStudy("Untitled study".into())]
    );
    page.click("empty-import");
    assert!(page.dialog_open());
}

#[gpui_kit::test]
fn studies_that_cannot_be_read_say_why(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, Vec::new(), &[], Some("The studies file is damaged"));
    assert_eq!(
        page.label("studies-error").as_deref(),
        Some("The studies file is damaged")
    );
    assert!(!page.shows("empty-new-study"));
}

#[gpui_kit::test]
fn studies_are_listed_newest_first_or_by_name(cx: &mut gpui_kit::TestAppContext) {
    let mut studies = three();
    studies.push(study("ten", "Study 10", NAJDORF, 0));
    studies.push(study("two", "Study 2", NAJDORF, 0));
    let mut page = open(cx, studies, &[]);
    assert_eq!(
        page.listed(),
        ["Game 6", "Club games", "Najdorf", "Study 10", "Study 2"]
    );
    assert!(page.shows("import-pgn"));
    assert!(page.shows("new-study"));

    page.click_label("Sort studies");
    page.press("down");
    page.press("enter");
    assert_eq!(
        page.listed(),
        ["Club games", "Game 6", "Najdorf", "Study 2", "Study 10"]
    );
    let kept = page.read_with(|_, cx| crate::prefs::get(cx).studies_sort);
    assert_eq!(kept, Some(kchess_contracts::types::StudiesSort::Name));

    page.reopen(Some(size()), StudiesPage::new);
    assert_eq!(page.listed()[0], "Club games");
}

#[gpui_kit::test]
fn a_search_finds_studies_by_name_players_or_event(cx: &mut gpui_kit::TestAppContext) {
    const MARK: &str = " (made once)";
    let mut page = open(cx, three(), &[]);
    assert_eq!(page.listed().len(), 3);
    page.on_page(|page, _, _| {
        for kept in page.summaries.borrow_mut().values_mut() {
            kept.search_text.push_str(MARK);
        }
    });
    let marked = |page: &StudiesPage| {
        let summaries = page.summaries.borrow();
        summaries.len() == 3
            && summaries
                .values()
                .all(|kept| kept.search_text.ends_with(MARK))
    };

    page.click_label("Search studies");
    page.type_text("carlsen WORLD");
    assert_eq!(page.listed(), ["Game 6"]);
    page.press("secondary-a");
    page.type_text("club");
    assert_eq!(page.listed(), ["Club games"]);
    page.press("secondary-a");
    page.type_text("najd");
    assert_eq!(page.listed(), ["Najdorf"]);
    assert!(page.read(marked), "searching reads the kept summaries");

    page.press("secondary-a");
    page.type_text("caruana");
    assert!(page.listed().is_empty());
    assert!(page.shows_label("Search studies"), "the search stays");
    page.press("secondary-a");
    page.press("backspace");
    assert_eq!(page.listed().len(), 3);
    assert!(page.read(marked));
}

#[gpui_kit::test]
fn a_study_opens_on_the_board_or_in_practice(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, three(), &[]);
    page.click("card-name-world");
    page.click("card-picture-club");
    page.choose_in_menu("Najdorf", "Open");
    assert_eq!(
        *page.board.opened(),
        ["world", "club", "najdorf"].map(|id| Open::Study(id.into()))
    );
    page.choose_in_menu("Game 6", "Drill as repertoire");
    assert_eq!(page.opened(), [r#"Practice:TrainStudy("world")"#]);
}

#[gpui_kit::test]
fn the_page_s_actions_start_or_import_a_study(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, vec![study("u", "Untitled study", NAJDORF, 1)], &[]);
    let actions = page.read_with(|page, cx| page.actions(cx));
    assert_eq!(actions, [Action::New, Action::Import]);
    use kchess_ui_nav::page::PageAction as _;
    assert_eq!(Action::New.info().id, "studies:new");
    assert_eq!(Action::Import.info().id, "studies:import");
    assert_eq!(page.read(|page| page.search_fields().len()), 1);

    let entity = page.page.clone();
    page.in_window(move |window, cx| StudiesPage::act(&entity, Action::New, window, cx));
    assert_eq!(
        *page.board.opened(),
        [Open::NewStudy("Untitled study 2".into())]
    );
    page.click("new-study");
    assert_eq!(page.board.opened().len(), 2);
    let entity = page.page.clone();
    page.in_window(move |window, cx| StudiesPage::act(&entity, Action::Import, window, cx));
    assert!(page.dialog_open());
}

#[gpui_kit::test]
fn a_study_is_renamed_unless_the_name_is_refused(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, three(), &[]);
    page.script
        .fail::<calls::StudyCommand>("Another study is named Sicilian.");
    page.choose_in_menu("Najdorf", "Rename…");
    page.press("secondary-a");
    page.type_text("Sicilian");
    page.click("name-confirm");
    assert_eq!(
        page.label("name-error").as_deref(),
        Some("Another study is named Sicilian.")
    );
    assert!(page.shows("name-confirm"), "the dialog stays");

    let core = page.core.clone();
    page.script
        .on::<calls::StudyCommand>(move |call| core.command((*call.command).clone()));
    page.click("name-confirm");
    page.after_animations();
    assert!(!page.shows("name-confirm"), "the dialog closed");
    assert_eq!(
        page.core.commands(),
        [StudyCommandFields::Rename {
            id: "najdorf".into(),
            name: "Sicilian".into()
        }]
    );
    assert_eq!(page.listed(), ["Game 6", "Club games", "Sicilian"]);
}

#[gpui_kit::test]
fn a_study_is_duplicated_deleted_and_brought_back(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, three(), &[]);
    page.choose_in_menu("Najdorf", "Duplicate");
    assert_eq!(page.listed()[0], "Najdorf (copy)");

    page.choose_in_menu("Club games", "Delete");
    assert!(!page.listed().contains(&"Club games".to_string()));
    assert!(page.notifications() > 0);
    page.after_animations();
    page.click("undo-delete");
    assert!(page.listed().contains(&"Club games".to_string()));
    let restored = page.core.commands().pop();
    assert!(
        matches!(restored, Some(StudyCommandFields::Restore { study }) if study.id == "club"),
        "Undo restores the study removed"
    );
}

#[gpui_kit::test]
fn a_refused_command_says_why(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, three(), &[]);
    page.script.fail::<calls::StudyCommand>("The disk is full");
    let before = page.notifications();
    let reads = page.script.count::<calls::Studies>();
    page.choose_in_menu("Najdorf", "Duplicate");
    assert_eq!(page.notifications(), before + 1, "a notification says why");
    assert_eq!(
        page.label("studies-error").as_deref(),
        Some("The disk is full")
    );
    assert!(page.script.count::<calls::Studies>() > reads, "read again");
    assert_eq!(page.listed().len(), 3);
}

#[gpui_kit::test]
fn a_lichess_copy_is_removed_and_uploaded_anew_from_its_menu(cx: &mut gpui_kit::TestAppContext) {
    let mut studies = three();
    studies.push(cloud_copy("copy", "Cloud lines", ALICE, "abcd1234"));
    let mut page = open(cx, studies, &[ALICE]);
    page.click_label("Actions for Najdorf");
    assert!(page.shows_label("Delete"));
    assert!(!page.shows_label("Upload a new cloud copy"));
    page.press("escape");
    page.click_label("Actions for Cloud lines");
    assert!(page.shows_label("Remove offline copy"));
    assert!(page.shows_label("Upload a new cloud copy"));
    page.press("escape");
    assert_eq!(page.label("upload-copy").as_deref(), Some("Upload changes"));
    assert_eq!(
        page.label("upload-najdorf").as_deref(),
        Some("Upload to Lichess")
    );
}

#[gpui_kit::test]
fn copy_pgn_puts_the_study_on_the_clipboard(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, three(), &[]);
    page.choose_in_menu("Game 6", "Copy PGN");
    let copied = page
        .app
        .cx()
        .read_from_clipboard()
        .and_then(|item| item.text())
        .expect("the PGN copied");
    let expected = crate::studies::document_pgn(&three()[1]);
    assert_eq!(copied, expected);
    assert!(copied.contains("Carlsen"));
    assert!(page.notifications() > 0);
}

#[gpui_kit::test]
fn an_imported_study_takes_the_name_typed_or_a_fresh_one(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, vec![study("i", "Imported study", NAJDORF, 1)], &[]);
    page.import(NAJDORF, Some("Sicilian"));
    page.click("import-run");
    page.after_animations();
    assert_eq!(last_made(&page).name, "Sicilian");
    page.import(NAJDORF, None);
    page.click("import-run");
    page.after_animations();
    assert_eq!(last_made(&page).name, "Imported study 2");
}

#[gpui_kit::test]
fn an_import_that_cannot_be_made_says_why(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, three(), &[]);
    page.import("1. e4 e5 2. Ke5 *", None);
    page.click("import-run");
    assert_eq!(
        page.label("import-study-error").as_deref(),
        Some(super::INVALID_IMPORT.as_str())
    );
    page.press("secondary-a");
    page.type_text("[Variant \"Bughouse\"]\n\n1. e4 d5 2. exd5 *");
    page.click("import-run");
    assert_eq!(
        page.label("import-study-error").as_deref(),
        Some(super::VARIANT_IMPORT.as_str())
    );
    assert!(page.core.commands().is_empty(), "nothing saved");

    page.script
        .fail::<calls::StudyCommand>("The library is full");
    page.press("secondary-a");
    page.type_text(NAJDORF);
    page.click("import-run");
    assert_eq!(
        page.label("import-study-error").as_deref(),
        Some("The library is full")
    );
    assert!(page.dialog_open(), "the dialog stays for another try");
    page.click("import-cancel");
    page.after_animations();
    assert!(!page.dialog_open());
}

#[gpui_kit::test]
fn a_dropped_file_opens_the_import_holding_it(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new(), &[]);
    let pgn = format!("{WORLD}\n\n{CLUB}");
    let dropped = pgn.clone();
    page.in_window(move |window, cx| StudiesPage::open_import_with(Some(dropped), window, cx));
    page.after_animations();
    assert!(page.enabled("import-run"));
    page.click("import-run");
    page.after_animations();
    assert_eq!(last_made(&page).chapters.len(), 2);
}

#[gpui_kit::test]
fn a_linked_study_uploads_its_changes_or_a_new_copy(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(
        cx,
        vec![cloud_copy("copy", "Cloud lines", ALICE, "abcd1234")],
        &[ALICE],
    );
    let synced = Arc::new(Mutex::new(Vec::new()));
    let requests = synced.clone();
    page.script.on::<calls::SyncLichessStudy>(move |call| {
        lock(&requests).push(call.request);
        Ok(Reply::Done(vec![ChapterInput {
            name: "Cloud lines".into(),
            pgn: NAJDORF.into(),
        }]))
    });
    let sent = lichess_takes_uploads(&page, "other999");
    page.click("upload-copy");
    let synced = lock(&synced).clone();
    assert_eq!(synced.len(), 1);
    assert_eq!(synced[0].study_id, "abcd1234");
    assert_eq!(synced[0].baseline, NAJDORF);
    assert!(lock(&sent).is_empty(), "not a new study");
    assert_eq!(page.script.count::<calls::LichessStudyChapters>(), 0);

    page.choose_in_menu("Cloud lines", "Upload a new cloud copy");
    assert_eq!(lock(&sent).len(), 1);
    let cloud = page.core.study("copy").and_then(|study| study.cloud);
    assert_eq!(cloud.map(|cloud| cloud.id).as_deref(), Some("other999"));

    let before = page.notifications();
    page.script
        .fail::<calls::SyncLichessStudy>("A chapter was deleted on Lichess");
    page.click("upload-copy");
    page.script
        .answer::<calls::SyncLichessStudy>(Reply::NeedsReconnect);
    page.click("upload-copy");
    assert_eq!(page.notifications(), before + 2);
    assert!(page.read(|page| page.uploading.is_none()));
}

#[gpui_kit::test]
fn an_upload_says_why_it_cannot_go(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(
        cx,
        vec![
            cloud_copy("copy", "Cloud lines", "bob", "abcd1234"),
            study("najdorf", "Najdorf", NAJDORF, 1),
        ],
        &[ALICE],
    );
    let before = page.notifications();
    page.click("upload-copy");
    assert_eq!(page.notifications(), before + 1, "switch to @bob");
    assert_eq!(page.script.count::<calls::SyncLichessStudy>(), 0);

    page.script
        .answer::<calls::ExportToLichessStudy>(Reply::NeedsReconnect);
    page.click("upload-najdorf");
    assert_eq!(page.notifications(), before + 2, "connect again");
    assert!(page.read(|page| page.uploading.is_none()));
    assert_eq!(
        page.core.study("najdorf").and_then(|study| study.cloud),
        None
    );

    page.script
        .answer::<calls::ExportToLichessStudy>(Reply::Done(StudyExport {
            unfinished: None,
            id: "newid123".into(),
        }))
        .answer::<calls::LichessStudyChapters>(Reply::NeedsReconnect);
    page.click("upload-najdorf");
    assert_eq!(page.notifications(), before + 3);
    assert_eq!(
        page.core
            .study("najdorf")
            .and_then(|study| study.cloud)
            .map(|cloud| cloud.id),
        Some("newid123".to_string()),
        "Lichess holds the study"
    );
}

#[gpui_kit::test]
fn a_rearranged_copy_of_another_account_is_uploaded_as_a_new_study(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut copy = cloud_copy("copy", "Cloud lines", "bob", "abcd1234");
    if let Some(cloud) = copy.cloud.as_mut() {
        cloud.structure_changed = true;
    }
    let mut page = open(cx, vec![copy], &[ALICE]);
    page.script
        .answer::<calls::SyncLichessStudy>(Reply::NeedsReconnect);
    let sent = lichess_takes_uploads(&page, "other999");
    page.click("upload-copy");
    assert_eq!(lock(&sent).len(), 1);
    assert_eq!(page.script.count::<calls::SyncLichessStudy>(), 0);
    let cloud = page
        .core
        .study("copy")
        .and_then(|study| study.cloud)
        .expect("linked");
    assert_eq!(
        (cloud.account.as_str(), cloud.id.as_str()),
        (ALICE, "other999")
    );
}

#[gpui_kit::test]
fn an_upload_with_no_account_asks_for_one(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, three(), &[]);
    page.click("upload-najdorf");
    assert_eq!(page.notifications(), 1);
    assert_eq!(page.script.count::<calls::ExportToLichessStudy>(), 0);
}

#[gpui_kit::test]
fn one_upload_at_a_time(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, three(), &[ALICE]);
    let sent = lichess_takes_uploads(&page, "newid123");
    let held = page.script.hold::<calls::ExportToLichessStudy>();
    page.click("upload-najdorf");
    assert_eq!(
        page.read(|page| page.uploading.clone()).as_deref(),
        Some("najdorf")
    );
    assert_eq!(page.disabled("upload-club"), Some(true));
    page.update(|page, window, cx| page.upload("club".into(), false, window, cx));
    held.release();
    page.settle();
    assert_eq!(lock(&sent).len(), 1);
    assert!(page.read(|page| page.uploading.is_none()));
}

#[gpui_kit::test]
fn the_lichess_tab_lists_the_account_s_studies(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, three(), &[ALICE]);
    page.script
        .answer::<calls::LichessStudies>(Reply::Done(vec![
            lichess_study("study001", "Endgames"),
            lichess_study("study002", "Openings"),
        ]));
    assert_eq!(
        page.label(("studies-tabs", 0usize)).as_deref(),
        Some("On this device · 3")
    );
    assert_eq!(page.script.count::<calls::LichessStudies>(), 0);
    page.show_lichess_tab();
    let asked = page.script.calls::<calls::LichessStudies>();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0][0].as_str(), Some(ALICE));
    assert!(page.shows("card-name-lichess-study001"));
    assert!(page.shows("card-name-lichess-study002"));
    assert!(
        page.listed().is_empty(),
        "this device's studies are on their tab"
    );
    assert_eq!(
        page.label("keep-study001").as_deref(),
        Some("Make available offline")
    );
    assert!(page.enabled("lichess-studies-download-all"));
    let kept = page.read_with(|_, cx| crate::prefs::get(cx).studies_tab);
    assert_eq!(kept, Some(kchess_contracts::types::StudiesTab::Lichess));

    page.show();
    assert_eq!(page.script.count::<calls::LichessStudies>(), 1);
    page.click("lichess-studies-refresh");
    assert_eq!(page.script.count::<calls::LichessStudies>(), 2);

    page.click(("studies-tabs", 0usize));
    assert_eq!(page.listed().len(), 3);
}

#[gpui_kit::test]
fn the_lichess_tab_says_when_there_is_nothing_or_why(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new(), &[ALICE]);
    page.show_lichess_tab();
    assert_eq!(
        page.status().as_deref(),
        Some("No studies on this account yet")
    );
    assert_eq!(page.disabled("lichess-studies-download-all"), Some(true));
    assert!(
        page.shows("import-pgn"),
        "the header's actions show on this tab"
    );

    page.script
        .answer::<calls::LichessStudies>(Reply::NeedsReconnect);
    page.click("lichess-studies-refresh");
    assert!(page.shows("lichess-studies-reconnect"), "offers to connect");
    assert_eq!(page.status(), None);

    page.script
        .answer::<calls::LichessStudies>(Reply::Done(Vec::new()));
    page.sign_in_again("lichess-studies-reconnect");
    assert!(!page.shows("lichess-studies-reconnect"));

    page.script
        .fail::<calls::LichessStudies>("Lichess is down for maintenance");
    page.click("lichess-studies-refresh");
    let status = page.status().expect("why");
    assert!(status.contains("Lichess is down"), "{status}");
}

#[gpui_kit::test]
fn studies_open_at_the_lichess_tab(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new(), &[ALICE]);
    page.in_window(super::open_lichess);
    assert_eq!(page.opened(), ["Studies"]);
    assert_eq!(page.script.count::<calls::LichessStudies>(), 1);
    assert!(page.shows("lichess-studies-refresh"));

    page.reopen(Some(size()), StudiesPage::new);
    page.show();
    assert!(page.shows("lichess-studies-refresh"));
}

#[gpui_kit::test]
fn a_lichess_study_opens_kept_offline_first(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new(), &[ALICE]);
    page.script
        .answer::<calls::LichessStudies>(Reply::Done(vec![lichess_study("study001", "Endgames")]))
        .answer::<calls::LichessStudyChapters>(Reply::Done(LichessStudyDownload {
            chapters: vec![
                ChapterInput {
                    name: "Lucena".into(),
                    pgn: "[FEN \"1K1k4/1P6/8/8/8/8/r7/2R5 w - - 0 1\"]\n\n1. Rd1+ *".into(),
                },
                ChapterInput {
                    name: "Philidor".into(),
                    pgn: NAJDORF.into(),
                },
            ],
            modified: Some(1000.),
        }));
    page.show_lichess_tab();
    page.click("card-name-lichess-study001");
    let copy = last_made(&page);
    assert_eq!(copy.name, "Endgames");
    assert_eq!(copy.chapters.len(), 2);
    let cloud = copy.cloud.clone().expect("a Lichess copy");
    assert_eq!(cloud.lichess_modified, Some(1000.));
    assert_eq!(*page.board.opened(), [Open::Study(copy.id.clone())]);
    assert!(!page.read(|page| page.lichess.busy));
    assert_eq!(
        page.label("keep-study001").as_deref(),
        Some("Download latest")
    );

    page.click("card-picture-lichess-study001");
    assert_eq!(page.script.count::<calls::LichessStudyChapters>(), 1);
    assert_eq!(page.board.opened().len(), 2);
}

#[gpui_kit::test]
fn a_lichess_study_that_cannot_be_kept_says_why(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new(), &[ALICE]);
    page.script
        .answer::<calls::LichessStudies>(Reply::Done(vec![lichess_study("study001", "Bughouse")]))
        .answer::<calls::LichessStudyChapters>(Reply::Done(LichessStudyDownload {
            chapters: vec![ChapterInput {
                name: "Bughouse".into(),
                pgn: "[Variant \"Bughouse\"]\n\n1. e4 d5 *".into(),
            }],
            modified: None,
        }));
    page.show_lichess_tab();
    page.click("card-name-lichess-study001");
    assert_eq!(
        page.status().as_deref(),
        Some(super::VARIANT_IMPORT.as_str())
    );
    assert!(page.board.opened().is_empty());
    assert!(page.core.commands().is_empty());

    page.script
        .answer::<calls::LichessStudyChapters>(Reply::NeedsReconnect);
    page.click("keep-study001");
    assert!(page.dialog_open(), "asks to connect again");
    page.press("escape");
    page.after_animations();

    page.script
        .fail::<calls::LichessStudyChapters>("Lichess took too long");
    page.click("keep-study001");
    let status = page.status().expect("why");
    assert!(status.contains("Lichess took too long"), "{status}");
    assert!(!page.read(|page| page.lichess.busy));

    page.script
        .answer::<calls::LichessStudyChapters>(Reply::Done(LichessStudyDownload {
            chapters: vec![ChapterInput {
                name: "Najdorf".into(),
                pgn: NAJDORF.into(),
            }],
            modified: None,
        }))
        .fail::<calls::StudyCommand>("The library is full");
    page.click("card-picture-lichess-study001");
    assert_eq!(page.status().as_deref(), Some("The library is full"));
    assert!(page.board.opened().is_empty());
}

#[gpui_kit::test]
fn every_lichess_study_is_kept_offline_at_once(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new(), &[ALICE]);
    let copy = |id: &str, name: &str, pgn: &str| LichessStudyCopy {
        id: id.into(),
        name: name.into(),
        chapters: vec![ChapterInput {
            name: name.into(),
            pgn: pgn.into(),
        }],
        modified: None,
    };
    page.script
        .answer::<calls::LichessStudies>(Reply::Done(vec![
            lichess_study("study001", "Endgames"),
            lichess_study("study002", "Openings"),
            lichess_study("study003", "Bughouse"),
        ]))
        .answer::<calls::LichessStudiesExport>(Reply::Done(vec![
            copy("study001", "Endgames", CLUB),
            copy("study002", "Openings", NAJDORF),
            copy(
                "study003",
                "Bughouse",
                "[Variant \"Bughouse\"]\n\n1. e4 d5 *",
            ),
        ]));
    page.show_lichess_tab();
    page.click("lichess-studies-download-all");
    assert_eq!(
        page.status().as_deref(),
        Some("2 studies available offline · 1 in variants KChess does not play left out")
    );
    assert_eq!(lock(&page.core.studies).len(), 2);
    assert_eq!(
        page.label("keep-study002").as_deref(),
        Some("Download latest")
    );
    assert_eq!(
        page.label(("studies-tabs", 0usize)).as_deref(),
        Some("On this device · 2")
    );

    page.script
        .fail::<calls::StudyCommand>("The library is full");
    page.click("lichess-studies-download-all");
    assert_eq!(
        page.status().as_deref(),
        Some("0 studies available offline · The library is full"),
        "the library refused the first, and the rest would fail alike"
    );

    page.script
        .answer::<calls::LichessStudiesExport>(Reply::NeedsReconnect);
    page.click("lichess-studies-download-all");
    assert!(page.dialog_open(), "asks to connect again");
    page.press("escape");
    page.after_animations();
}

#[gpui_kit::test]
fn keeping_every_study_offline_saves_the_board_first_and_shows_it_the_new_moves(
    cx: &mut gpui_kit::TestAppContext,
) {
    let copy = cloud_copy("copy", "Endgames", ALICE, "endgame1");
    let mut page = open(cx, vec![copy], &[ALICE]);
    page.script
        .answer::<calls::LichessStudies>(Reply::Done(vec![lichess_study("endgame1", "Endgames")]))
        .answer::<calls::LichessStudiesExport>(Reply::Done(vec![LichessStudyCopy {
            id: "endgame1".into(),
            name: "Endgames".into(),
            chapters: vec![ChapterInput {
                name: "Endgames".into(),
                pgn: CLUB.into(),
            }],
            modified: None,
        }]));
    page.board.save_with(Some(Ok(())));
    page.show_lichess_tab();
    page.click("lichess-studies-download-all");
    assert_eq!(page.board.saves(), 1, "the board's edits saved first");
    assert_eq!(*page.board.opened(), [Open::StudyChanged("copy".into())]);
    assert_eq!(page.status().as_deref(), Some("1 study available offline"));
}

#[gpui_kit::test]
fn keeping_every_study_offline_says_whose_edits_were_kept(cx: &mut gpui_kit::TestAppContext) {
    let copy = cloud_copy("copy", "Endgames", ALICE, "endgame1");
    let mut page = open(cx, vec![copy], &[ALICE]);
    page.script
        .answer::<calls::LichessStudies>(Reply::Done(vec![lichess_study("endgame1", "Endgames")]))
        .answer::<calls::LichessStudiesExport>(Reply::Done(vec![LichessStudyCopy {
            id: "endgame1".into(),
            name: "Endgames".into(),
            chapters: vec![ChapterInput {
                name: "Endgames".into(),
                pgn: CLUB.into(),
            }],
            modified: None,
        }]));
    *lock(&page.core.conflict) = true;
    page.show_lichess_tab();
    page.click("lichess-studies-download-all");
    let status = page.status().expect("what happened");
    assert!(
        status.starts_with("1 study available offline · Your offline edits were kept"),
        "{status}"
    );
    assert_eq!(lock(&page.core.studies).len(), 2);
}

#[gpui_kit::test]
fn the_analysis_board_is_sent_to_a_lichess_study(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, three(), &[ALICE]);
    page.script
        .answer::<calls::LichessStudies>(Reply::Done(vec![lichess_study("study001", "Endgames")]));
    let sent = lichess_takes_uploads(&page, "newid123");
    page.board.show(showing("world", WORLD));
    page.show_lichess_tab();
    let reads = page.script.count::<calls::LichessStudies>();
    page.click("lichess-studies-send");
    assert_eq!(
        lock(&sent).pop(),
        Some((ALICE.into(), String::new(), "Game 6".into(), WORLD.into()))
    );
    assert_eq!(
        page.status().as_deref(),
        Some("Created a private study with “Game 6”")
    );
    assert_eq!(page.script.count::<calls::LichessStudies>(), reads + 1);

    page.click_label("Send the analysis board to");
    page.press("down");
    page.press("enter");
    page.board.show(showing("", NAJDORF));
    page.click("lichess-studies-send");
    assert_eq!(
        lock(&sent).pop(),
        Some((
            ALICE.into(),
            "study001".into(),
            "KChess analysis".into(),
            NAJDORF.into()
        ))
    );
    assert_eq!(
        page.status().as_deref(),
        Some("Added “KChess analysis” as a chapter")
    );

    let before = page.notifications();
    page.script
        .fail::<calls::ExportToLichessStudy>("Lichess refused the PGN");
    page.click("lichess-studies-send");
    assert_eq!(page.notifications(), before + 1);
    assert!(!page.read(|page| page.lichess.busy));

    page.script
        .answer::<calls::ExportToLichessStudy>(Reply::NeedsReconnect);
    page.click("lichess-studies-send");
    assert!(page.dialog_open(), "asks to connect again");
    page.press("escape");
    page.after_animations();

    page.board.show(None);
    let calls = page.script.count::<calls::ExportToLichessStudy>();
    page.click("lichess-studies-send");
    assert_eq!(page.script.count::<calls::ExportToLichessStudy>(), calls);
}

#[gpui_kit::test]
fn the_lichess_tab_follows_the_account_chosen(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new(), &[ALICE, "bob"]);
    page.script.on::<calls::LichessStudies>(|call| {
        Ok(Reply::Done(vec![lichess_study(
            &format!("{}-1", call.account.as_str()),
            "Theirs",
        )]))
    });
    let sent = lichess_takes_uploads(&page, "newid123");
    page.board.show(showing("", NAJDORF));
    page.show_lichess_tab();
    assert!(page.shows("card-name-lichess-alice-1"));
    page.click_label("Send the analysis board to");
    page.press("down");
    page.press("enter");

    page.click_label("Account");
    page.press("down");
    page.press("enter");
    assert_eq!(page.read(|page| page.lichess.account.clone()), "bob");
    assert!(page.shows("card-name-lichess-bob-1"));
    assert!(!page.shows("card-name-lichess-alice-1"));
    page.click("lichess-studies-send");
    let (account, target, _, _) = lock(&sent).pop().expect("sent");
    assert_eq!(account, "bob");
    assert_ne!(target, "alice-1", "never another account's study");

    *lock(&page.core.accounts) = vec![ALICE.into()];
    let script = page.script();
    page.in_window(move |_, cx| script.changed_elsewhere(cx, vec![ProfileArea::Accounts]));
    assert_eq!(page.read(|page| page.lichess.account.clone()), ALICE);
    assert!(!page.shows_label("Account"), "one account, no choice");
    assert!(page.read(|page| page.lichess.entries.len() == 1));

    lock(&page.core.accounts).clear();
    let script = page.script();
    page.in_window(move |_, cx| script.changed_elsewhere(cx, vec![ProfileArea::Accounts]));
    assert!(!page.shows(("studies-tabs", 1usize)));
    assert!(page.shows("empty-new-study"));
}
