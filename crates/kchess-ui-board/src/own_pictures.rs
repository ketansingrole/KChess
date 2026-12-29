use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, LazyLock, PoisonError, RwLock};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use gpui_kit::{App, Global, SharedString, Task};
use kchess_contracts::check::PicturePath;
use kchess_contracts::types::{FrontendPreferences, OwnPicture, OwnPictureOf, PictureSquares};
use kchess_contracts::{CoreError, calls};
use kchess_domain::looks::is_picture;
use kchess_ui_app::core::AppCore;
use kchess_ui_app::log::ResultExt as _;
use kchess_ui_app::settings::{SettingsChanged, SettingsHandle};

const FOLDER: &str = "own/";

struct Held {
    bytes: Arc<[u8]>,
    squares: Option<PictureSquares>,
}

static HELD: LazyLock<RwLock<HashMap<String, Held>>> = LazyLock::new(RwLock::default);

fn held<T>(id: &str, read: impl FnOnce(&Held) -> T) -> Option<T> {
    HELD.read()
        .unwrap_or_else(PoisonError::into_inner)
        .get(id)
        .map(read)
}

pub(crate) fn is_path(path: &str) -> bool {
    path.starts_with(FOLDER)
}

pub(crate) fn path(id: &str) -> Option<SharedString> {
    held(id, |_| format!("{FOLDER}{id}").into())
}

pub(crate) fn file(path: &str) -> Option<Arc<[u8]>> {
    held(path.strip_prefix(FOLDER)?, |picture| {
        Arc::clone(&picture.bytes)
    })
}

pub(crate) fn squares(id: &str) -> Option<PictureSquares> {
    held(id, |picture| picture.squares.clone())?
}

#[doc(hidden)]
pub fn hold(picture: &OwnPicture) -> Result<(), base64::DecodeError> {
    let bytes = STANDARD.decode(&picture.base64)?.into();
    HELD.write().unwrap_or_else(PoisonError::into_inner).insert(
        picture.id.clone(),
        Held {
            bytes,
            squares: picture.squares.clone(),
        },
    );
    Ok(())
}

#[derive(Default)]
struct Asked(HashSet<String>);

impl Global for Asked {}

pub fn init(cx: &mut App) {
    let settings = cx.global::<SettingsHandle>().0.clone();
    cx.subscribe(&settings, |_, _: &SettingsChanged, cx| read_missing(cx))
        .detach();
    read_missing(cx);
}

fn used(frontend: &FrontendPreferences) -> impl Iterator<Item = &str> {
    frontend
        .own_pieces
        .pictures()
        .chain([frontend.own_board_picture.as_str()])
        .filter(|id| is_picture(id))
}

fn read_missing(cx: &mut App) {
    let missing: Vec<String> = used(kchess_ui_app::settings::frontend(cx))
        .filter(|id| held(id, |_| ()).is_none())
        .map(str::to_owned)
        .collect();
    let asked = &mut cx.default_global::<Asked>().0;
    let before = asked.len();
    asked.extend(missing);
    if asked.len() == before {
        return;
    }
    let pictures = cx.global::<AppCore>().request(calls::OwnPictures {});
    cx.spawn(async move |cx| {
        let Some(pictures) = pictures.await.warn_on_err() else {
            return;
        };
        for picture in &pictures {
            hold(picture).warn_on_err();
        }
        cx.update(App::refresh_windows);
    })
    .detach();
}

pub fn add(path: &Path, of: OwnPictureOf, cx: &App) -> Task<Result<OwnPicture, CoreError>> {
    let path = path.to_string_lossy().into_owned();
    let added = cx.global::<AppCore>().request(calls::build(|| {
        Ok(calls::AddOwnPicture {
            path: PicturePath::new(path)?,
            of,
        })
    }));
    cx.spawn(async move |_| {
        let picture = added.await?;
        hold(&picture).map_err(|cause| {
            CoreError::caused_by(
                kchess_contracts::said::THAT_PICTURE_COULD_NOT_BE_USED,
                cause,
            )
        })?;
        Ok(picture)
    })
}
