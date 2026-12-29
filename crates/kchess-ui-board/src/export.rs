use kchess_contracts::calls;
use kchess_contracts::check::{OptionalAccount, PgnText};
use kchess_ui::notice::PushNotice as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use futures::StreamExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::h_flex;
use kchess_ui::notice::Notice;

use crate::game_image::{self, ImageOptions};
use crate::game_pdf::{Chapter, Document};
use kchess_ui::icon;

pub fn save_text(
    name: &str,
    text: String,
    cx: &mut App,
) -> impl Future<Output = Option<Result<PathBuf, String>>> + 'static + use<> {
    save_bytes(name, text.into_bytes(), cx)
}

pub fn save_bytes(
    name: &str,
    data: Vec<u8>,
    cx: &mut App,
) -> impl Future<Output = Option<Result<PathBuf, String>>> + 'static + use<> {
    save_when_made(name, Task::ready(data), cx)
}

pub fn save_diagnostics(
    version: String,
    problem: Option<String>,
    cx: &mut App,
) -> impl Future<Output = Option<Result<PathBuf, String>>> + 'static + use<> {
    let composing = cx.background_spawn(async move {
        kchess_ui_app::log::diagnostics(&version, problem.as_deref()).into_bytes()
    });
    save_when_made(&kchess_ui_app::log::diagnostics_file_name(), composing, cx)
}

fn save_when_made(
    name: &str,
    data: Task<Vec<u8>>,
    cx: &mut App,
) -> impl Future<Output = Option<Result<PathBuf, String>>> + 'static + use<> {
    let chosen = choose_new_path(name, cx);
    let executor = cx.background_executor().clone();
    async move {
        match chosen.await? {
            Ok(path) => Some(write_file(&executor, path, data.await).await),
            Err(cause) => Some(Err(cause)),
        }
    }
}

pub fn write_file(
    executor: &BackgroundExecutor,
    path: PathBuf,
    data: Vec<u8>,
) -> Task<Result<PathBuf, String>> {
    write_with(executor, path, data, |path, data| {
        std::fs::write(path, data)
    })
}

fn write_with(
    executor: &BackgroundExecutor,
    path: PathBuf,
    data: Vec<u8>,
    write: impl FnOnce(&std::path::Path, Vec<u8>) -> std::io::Result<()> + Send + 'static,
) -> Task<Result<PathBuf, String>> {
    executor.spawn(async move {
        write(&path, data)
            .map(|()| path)
            .map_err(|cause| cause.to_string())
    })
}

pub fn saved_notice(title: impl Into<SharedString>, path: PathBuf) -> Notice {
    Notice::new().title(title).action(
        "show-in-folder",
        text::board::SHOW_IN_FOLDER.as_str(),
        move |_, cx| cx.reveal_path(&path),
    )
}

pub fn choose_new_path(
    name: &str,
    cx: &mut App,
) -> impl Future<Output = Option<Result<PathBuf, String>>> + 'static + use<> {
    let folder = dirs::download_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    let chosen = cx.prompt_for_new_path(&folder, Some(name));
    let extension = std::path::Path::new(name)
        .extension()
        .map(|extension| extension.to_os_string());
    let files = cx.background_executor().clone();
    async move {
        match chosen.await {
            Ok(Ok(Some(path))) => Some(Ok(files
                .spawn(async move { with_extension(path, extension.as_deref()) })
                .await)),
            Ok(Ok(None)) | Err(_) => None,
            Ok(Err(cause)) => Some(Err(cause.to_string())),
        }
    }
}

fn with_extension(path: PathBuf, extension: Option<&std::ffi::OsStr>) -> PathBuf {
    match extension {
        Some(extension) if path.extension().is_none() => {
            let mut name = path.clone().into_os_string();
            name.push(".");
            name.push(extension);
            let added = PathBuf::from(name);
            if added.exists() { path } else { added }
        }
        _ => path,
    }
}

pub fn game_file_name(white: &str, black: &str) -> String {
    let today = crate::dates::today_iso();
    file_name(&text::board::vs(white, black, &today))
}

pub fn file_name(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric() || " _.()+-".contains(*c))
        .take(80)
        .collect()
}

use crate::game::played::PlayedGame;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Gif,
    Png,
    Pgn,
    Pdf,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Gif => "gif",
            Kind::Png => "png",
            Kind::Pgn => "pgn",
            Kind::Pdf => "pdf",
        }
    }
}

fn game_pgn(game: &PlayedGame) -> Option<String> {
    if let Some(pgn) = &game.pgn {
        return Some(pgn.clone());
    }
    let result = kchess_domain::result::GameResult::from(game.result).as_str();
    let date = crate::dates::today_pgn();
    kchess_domain::pgn::setup_pgn(
        game.setup.variant,
        &game.setup.fen,
        &game.moves,
        &[
            (kchess_domain::pgn::tag::BLACK, &game.black),
            (kchess_domain::pgn::tag::DATE, &date),
            (kchess_domain::pgn::tag::RESULT, result),
            (kchess_domain::pgn::tag::WHITE, &game.white),
        ],
    )
    .ok()
}

fn shown_fen(game: &PlayedGame) -> Option<String> {
    let moves = match &game.shown {
        Some(shown) => shown.clone(),
        None => game.moves[..game.ply.unwrap_or(game.moves.len()).min(game.moves.len())].to_vec(),
    };
    let position = crate::game::view::position_at(&game.setup, &moves, moves.len())?;
    Some(shakmaty::fen::Fen::from_position(&position, shakmaty::EnPassantMode::Legal).to_string())
}

pub(crate) fn copy(text: Option<String>, what: &str, window: &mut Window, cx: &mut App) {
    match text {
        Some(text) => {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            window.push_notice(SharedString::from(text::board::copied(what)), cx);
        }
        None => kchess_ui_app::notifications::error(
            None,
            text::board::could_not_copy_the(what),
            window,
            cx,
        ),
    }
}

pub fn copy_pgn(game: &PlayedGame, window: &mut Window, cx: &mut App) {
    copy(game_pgn(game), "PGN", window, cx);
}

pub(crate) fn copy_fen(game: &PlayedGame, window: &mut Window, cx: &mut App) {
    copy(shown_fen(game), "FEN", window, cx);
}

#[derive(Default)]
pub struct Exporter {
    busy: bool,
    uploading: bool,
    progress: String,
    cancel: Option<Arc<AtomicBool>>,
}

impl Drop for Exporter {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Exporter {
    fn stop(&mut self) {
        if let Some(cancel) = &self.cancel {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    fn runs(&self, cancel: &Arc<AtomicBool>) -> bool {
        self.cancel
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, cancel))
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        self.busy = false;
        self.progress.clear();
        self.cancel = None;
        cx.notify();
    }

    fn upload(&mut self, game: PlayedGame, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.uploading {
            return;
        }
        let link = if let Some(id) = &game.lichess_id {
            Ok(format!("https://lichess.org/{id}"))
        } else {
            let account = crate::accounts::handle(cx)
                .read(cx)
                .active(cx)
                .unwrap_or_default();
            let Some(pgn) = game_pgn(&game) else {
                kchess_ui_app::notifications::error(
                    Some(text::board::COULD_NOT_UPLOAD_THE_GAME.as_str()),
                    text::board::THAT_GAME_CANNOT_BE_REPLAYED,
                    window,
                    cx,
                );
                return;
            };
            Err(cx
                .global::<crate::core::AppCore>()
                .request(calls::build(|| {
                    Ok(calls::ImportGame {
                        account: OptionalAccount::new(account)?,
                        pgn: PgnText::new(pgn)?,
                    })
                })))
        };
        self.uploading = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let url = match link {
                Ok(url) => Ok(url),
                Err(upload) => upload.await.map(|game| game.url),
            };
            this.update_in(cx, |this, window, cx| {
                this.uploading = false;
                cx.notify();
                match url {
                    Ok(url) => {
                        cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                        window.push_notice(
                            Notice::new()
                                .title(text::board::COPIED_THE_LICHESS_LINK)
                                .message(url),
                            cx,
                        );
                    }
                    Err(cause) => kchess_ui_app::notifications::error(
                        Some(text::board::COULD_NOT_UPLOAD_THE_GAME.as_str()),
                        kchess_ui_app::loading::failure("export", &cause),
                        window,
                        cx,
                    ),
                }
            })
            .ok();
        })
        .detach();
    }

    fn save(&mut self, kind: Kind, game: PlayedGame, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let own = Arc::clone(&cancel);
        self.busy = true;
        self.progress.clear();
        self.cancel = Some(cancel.clone());
        cx.notify();
        let name = format!(
            "{}.{}",
            game_file_name(&game.white, &game.black),
            kind.name()
        );
        let frontend = &crate::settings::frontend(cx);
        let options = ImageOptions {
            setup: game.setup.clone(),
            moves: game.moves.clone(),
            orientation: game.orientation,
            board: crate::board::looks::chosen_board(frontend).into_owned(),
            pieces: crate::board::looks::Pieces::chosen(frontend, game.orientation),
            white: game.white.clone(),
            black: game.black.clone(),
            size: 360,
        };
        let (sender, mut heard) = futures::channel::mpsc::unbounded::<(usize, usize)>();
        let work = cx.background_spawn(async move {
            match kind {
                Kind::Gif => game_image::game_gif(&options, 80, &cancel, |done, total| {
                    let _ = sender.unbounded_send((done, total));
                }),
                Kind::Png => match &game.shown {
                    Some(shown) => game_image::position_png(
                        &ImageOptions {
                            moves: shown.clone(),
                            ..options
                        },
                        shown.len(),
                    ),
                    None => {
                        game_image::position_png(&options, game.ply.unwrap_or(game.moves.len()))
                    }
                },
                Kind::Pdf => game_pgn(&game)
                    .ok_or_else(|| text::board::THAT_GAME_CANNOT_BE_REPLAYED.to_string())
                    .and_then(|pgn| {
                        Document {
                            title: format!("{} – {}", game.white, game.black),
                            on_the_first_page: false,
                            chapters: vec![Chapter { name: None, pgn }],
                            orientation: game.orientation,
                        }
                        .pdf()
                    }),
                Kind::Pgn => game_pgn(&game)
                    .map(String::into_bytes)
                    .ok_or_else(|| text::board::THAT_GAME_CANNOT_BE_REPLAYED.to_string()),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            while let Some((done, total)) = heard.next().await {
                this.update(cx, |this, cx| {
                    if this.runs(&own) {
                        this.progress = format!("{done}/{total}");
                        cx.notify();
                    }
                })
                .ok();
            }
            let data = work.await;
            let stopped = own.load(Ordering::Relaxed) || this.upgrade().is_none();
            let outcome = match data {
                _ if stopped => None,
                Err(cause) => Some(Err(cause)),
                Ok(data) => match cx.update(|_, cx| save_bytes(&name, data, cx)) {
                    Ok(saving) => saving.await,
                    Err(_) => None,
                },
            };
            this.update_in(cx, |this, window, cx| {
                if this.runs(&own) {
                    this.finish(cx);
                }
                match outcome {
                    Some(Ok(path)) => window.push_notice(
                        saved_notice(text::board::saved_the(kind.name().to_uppercase()), path),
                        cx,
                    ),
                    Some(Err(cause)) => kchess_ui_app::notifications::error(
                        Some(text::board::COULD_NOT_EXPORT_THE_GAME.as_str()),
                        cause,
                        window,
                        cx,
                    ),
                    None => {}
                }
            })
            .ok();
        })
        .detach();
    }
}

fn cancelling(row: Div, id: &'static str, progress: String, cancel: WeakEntity<Exporter>) -> Div {
    row.child(
        div()
            .w(px(112.))
            .flex_none()
            .text_size(font::SMALL)
            .child(progress),
    )
    .child(
        Button::new((id, 1usize))
            .ghost()
            .small()
            .label(text::board::CANCEL_EXPORT)
            .on_click(move |_, _, cx| {
                cancel
                    .update(cx, |exporter, cx| {
                        exporter.stop();
                        exporter.finish(cx);
                    })
                    .ok();
            }),
    )
}

fn files_to_save(menu: PopupMenu, target: &WeakEntity<Exporter>, game: &PlayedGame) -> PopupMenu {
    let item = |label: text::Message, glyph, kind: Kind| {
        let (target, game) = (target.clone(), game.clone());
        PopupMenuItem::new(label)
            .icon(glyph)
            .on_click(move |_, window, cx| {
                target
                    .update(cx, |exporter, cx| {
                        exporter.save(kind, game.clone(), window, cx)
                    })
                    .ok();
            })
    };
    menu.item(item(
        text::board::ANIMATED_GIF_OF_THE_GAME,
        icon("film"),
        Kind::Gif,
    ))
    .item(item(
        text::board::PNG_OF_THIS_POSITION,
        icon("image"),
        Kind::Png,
    ))
    .item(item(text::board::PGN_FILE, icon("file-text"), Kind::Pgn))
    .item(item(
        text::board::PDF_WITH_DIAGRAMS,
        icon("book-open"),
        Kind::Pdf,
    ))
}

type WritePgn = std::rc::Rc<dyn Fn(&App) -> Option<String>>;

pub struct Exported {
    game: PlayedGame,
    write_pgn: Option<WritePgn>,
}

impl Exported {
    pub fn written_when_asked(
        game: PlayedGame,
        write_pgn: impl Fn(&App) -> Option<String> + 'static,
    ) -> Exported {
        Exported {
            game,
            write_pgn: Some(std::rc::Rc::new(write_pgn)),
        }
    }
}

impl From<PlayedGame> for Exported {
    fn from(game: PlayedGame) -> Exported {
        Exported {
            game,
            write_pgn: None,
        }
    }
}

pub fn export_menu(
    id: &'static str,
    exporter: &Entity<Exporter>,
    exported: impl Into<Exported>,
    anchor: Anchor,
    copy: bool,
    cx: &App,
) -> impl IntoElement {
    let Exported { game, write_pgn } = exported.into();
    let state = exporter.read(cx);
    let busy = state.busy;
    let progress = if state.progress.is_empty() {
        text::board::PREPARING_EXPORT.to_string()
    } else {
        state.progress.clone()
    };
    let uploading = state.uploading;
    let disabled = busy || uploading || (game.moves.is_empty() && game.ply.is_none());
    let can_upload =
        game.lichess_id.is_some() || (crate::network::online(cx) && !game.moves.is_empty());
    let target = exporter.downgrade();
    let broadcaster = crate::accounts::handle(cx)
        .read(cx)
        .active(cx)
        .filter(|_| crate::network::online(cx) && !game.moves.is_empty());
    h_flex()
        .gap(space::XS)
        .when(busy, |row| cancelling(row, id, progress, target.clone()))
        .child(
            Button::new(id)
                .ghost()
                .small()
                .icon(icon("download"))
                .label(text::board::EXPORT)
                .loading(busy || uploading)
                .disabled(disabled)
                .dropdown_menu_with_anchor(anchor, move |menu, _, cx| {
                    let mut game = game.clone();
                    if let Some(write_pgn) = &write_pgn {
                        game.pgn = write_pgn(cx);
                    }
                    let (upload_target, upload_game) = (target.clone(), game.clone());
                    let (pgn_game, fen_game) = (game.clone(), game.clone());
                    let (broadcaster, push_game) = (broadcaster.clone(), game.clone());
                    files_to_save(menu, &target, &game)
                        .when(copy, |menu| {
                            menu.separator()
                                .item(
                                    PopupMenuItem::new(text::board::COPY_PGN)
                                        .icon(icon("copy"))
                                        .on_click(move |_, window, cx| {
                                            copy_pgn(&pgn_game, window, cx)
                                        }),
                                )
                                .item(
                                    PopupMenuItem::new(text::board::COPY_FEN)
                                        .icon(icon("copy"))
                                        .on_click(move |_, window, cx| {
                                            copy_fen(&fen_game, window, cx)
                                        }),
                                )
                        })
                        .separator()
                        .item(
                            PopupMenuItem::new(text::board::LICHESS_LINK)
                                .icon(icon("link"))
                                .disabled(!can_upload)
                                .on_click(move |_, window, cx| {
                                    upload_target
                                        .update(cx, |exporter, cx| {
                                            exporter.upload(upload_game.clone(), window, cx)
                                        })
                                        .ok();
                                }),
                        )
                        .when_some(broadcaster, |menu, account| {
                            menu.item(
                                PopupMenuItem::new(text::board::SEND_TO_A_BROADCAST)
                                    .icon(icon("radio"))
                                    .on_click(move |_, window, cx| {
                                        crate::broadcast_push::open(
                                            account.clone(),
                                            None,
                                            game_pgn(&push_game),
                                            window,
                                            cx,
                                        )
                                    }),
                            )
                        })
                }),
        )
}

pub(crate) const DROPPED_MAX: u64 = 2 * 1024 * 1024;

pub fn choose_game_file<V: 'static>(
    window: &mut Window,
    cx: &mut Context<V>,
    read: impl FnOnce(&mut V, Option<String>, &mut Window, &mut Context<V>) + 'static,
) {
    let chosen = kchess_ui_app::file_prompt::choose_file(text::DROP_TO_OPEN, window, cx);
    cx.spawn_in(window, async move |this, cx| {
        let Some(path) = chosen.await else {
            return;
        };
        let text = cx
            .background_spawn(async move { read_game_file(&path) })
            .await;
        this.update_in(cx, |this, window, cx| read(this, text, window, cx))
            .ok();
    })
    .detach();
}

pub fn read_game_file(path: &std::path::Path) -> Option<String> {
    let readable = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            ["pgn", "fen", "txt"].contains(&extension.to_ascii_lowercase().as_str())
        });
    if !readable {
        return None;
    }
    if !std::fs::metadata(path).ok()?.is_file() {
        return None;
    }
    use std::io::Read as _;
    let file = std::fs::File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > DROPPED_MAX {
        return None;
    }
    let mut text = String::new();
    file.take(DROPPED_MAX + 1).read_to_string(&mut text).ok()?;
    (text.len() as u64 <= DROPPED_MAX).then_some(text)
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use super::read_game_file;
    use super::{PlayedGame, game_pgn, shown_fen};
    use kchess_domain::variant::{Setup, Variant};
    use shakmaty::Color;

    fn game(variant: Variant, fen: &str, moves: &[&str], ply: Option<usize>) -> PlayedGame {
        let mut game = PlayedGame::new(
            Setup {
                variant,
                fen: fen.into(),
            },
            moves.iter().map(|uci| uci.to_string()).collect(),
            Color::White,
            "White",
            "Black",
        );
        game.ply = ply;
        game
    }

    #[test]
    fn the_fen_is_the_position_shown() {
        let standard = crate::game::STANDARD_FEN;
        let moves = ["e2e4", "e7e5"];
        assert_eq!(
            shown_fen(&game(Variant::Standard, standard, &moves, None)).as_deref(),
            Some("rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2")
        );
        assert_eq!(
            shown_fen(&game(Variant::Standard, standard, &moves, Some(0))).as_deref(),
            Some(standard)
        );
        let mut variation = game(Variant::Standard, standard, &moves, None);
        variation.shown = Some(vec!["d2d4".into()]);
        assert_eq!(
            shown_fen(&variation).as_deref(),
            Some("rnbqkbnr/pppppppp/8/8/3P4/8/PPP1PPPP/RNBQKBNR b KQkq - 0 1")
        );
        let pocket = "rnb1kbnr/ppp1pppp/8/3q4/8/8/PPPP1PPP/RNBQKBNR[Pp] w KQkq - 0 3";
        let fen = shown_fen(&game(Variant::Crazyhouse, pocket, &["P@e3"], None)).expect("a FEN");
        assert!(fen.contains("[p]"), "{fen}");
    }

    #[test]
    fn a_pgn_names_its_players_and_result() {
        let mut played = game(
            Variant::Standard,
            crate::game::STANDARD_FEN,
            &["e2e4", "e7e5"],
            None,
        );
        (played.white, played.black) = ("You".into(), "Stockfish".into());
        let pgn = game_pgn(&played).unwrap();
        assert!(pgn.contains("[White \"You\"]"));
        assert!(pgn.contains("[Result \"*\"]"));
        assert!(pgn.contains("1. e4 e5"));
    }

    #[test]
    fn a_pgn_keeps_its_tags_in_every_language() {
        use kchess_ui::text::{Language, use_language_on_this_thread};
        let mut played = game(
            Variant::Standard,
            crate::game::STANDARD_FEN,
            &["e2e4"],
            None,
        );
        (played.white, played.black) = ("Ann".into(), "Bob".into());
        for language in Language::CHOOSABLE {
            use_language_on_this_thread(Some(language));
            let pgn = game_pgn(&played);
            use_language_on_this_thread(None);
            let pgn = pgn.unwrap();
            for tag in [
                "[White \"Ann\"]",
                "[Black \"Bob\"]",
                "[Result \"*\"]",
                "[Date \"2",
            ] {
                assert!(pgn.contains(tag), "{language:?}: {pgn}");
            }
            assert!(kchess_domain::tree::TreeNode::from_pgn(&pgn).is_some());
        }
    }

    #[cfg(unix)]
    #[test]
    #[expect(
        clippy::disallowed_methods,
        reason = "the test's own thread waits for mkfifo, which ends at once"
    )]
    fn a_fifo_named_like_a_game_is_refused_without_waiting() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("game.pgn");
        let made = std::process::Command::new("mkfifo")
            .arg(&path)
            .status()
            .expect("mkfifo runs");
        assert!(made.success());
        let (answer, answered) = std::sync::mpsc::channel();
        std::thread::spawn(move || answer.send(read_game_file(&path)).ok());
        let read = answered
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("the read answers without waiting for a writer");
        assert_eq!(read, None);
    }

    #[cfg(unix)]
    #[test]
    fn a_device_behind_a_game_name_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("game.pgn");
        std::os::unix::fs::symlink("/dev/zero", &path).unwrap();
        assert_eq!(read_game_file(&path), None);
    }

    #[gpui_kit::test]
    fn an_export_is_written_off_the_main_thread(cx: &mut gpui_kit::TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let executor = cx.executor();
        let watched = executor.clone();
        let on_main = std::sync::Arc::new(std::sync::Mutex::new(None));
        let seen = on_main.clone();
        let written = super::write_with(
            &executor,
            folder.path().join("game.pgn"),
            b"1. e4 *".to_vec(),
            move |path, data| {
                *seen.lock().unwrap() = Some(watched.is_main_thread());
                std::fs::write(path, data)
            },
        );
        cx.run_until_parked();
        assert_eq!(*on_main.lock().unwrap(), Some(false));
        let path = cx.foreground_executor().block_test(written).unwrap();
        assert_eq!(std::fs::read_to_string(path).unwrap(), "1. e4 *");
    }

    #[gpui_kit::test]
    fn a_saved_export_reaches_its_file(cx: &mut gpui_kit::TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let chosen = folder.path().join("game.pgn");
        let saving = cx.update(|cx| super::save_text("game.pgn", "1. d4 *".into(), cx));
        let saved = cx.foreground_executor().spawn(saving);
        cx.run_until_parked();
        let place = chosen.clone();
        cx.simulate_new_path_selection(move |_| Some(place));
        cx.run_until_parked();
        let saved = cx.foreground_executor().block_test(saved);
        assert_eq!(saved, Some(Ok(chosen.clone())));
        assert_eq!(std::fs::read_to_string(chosen).unwrap(), "1. d4 *");
    }
}
