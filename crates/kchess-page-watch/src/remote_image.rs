use kchess_ui::text;
use std::collections::HashMap;
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::LichessPictureUrl;
use kchess_contracts::types::{LichessPicture, PictureFormat};
use kchess_ui_app::core::AppCore;
use kchess_ui_app::log::ResultExt as _;

enum State {
    Loading,
    Ready(Arc<Image>),
    Failed,
}

#[derive(Default)]
pub(crate) struct RemoteImages {
    images: HashMap<String, State>,
}

struct RemoteImagesHandle(Entity<RemoteImages>);

impl Global for RemoteImagesHandle {}

pub(crate) fn handle(cx: &mut App) -> Entity<RemoteImages> {
    if !cx.has_global::<RemoteImagesHandle>() {
        let images = cx.new(|_| RemoteImages::default());
        cx.set_global(RemoteImagesHandle(images));
    }
    cx.global::<RemoteImagesHandle>().0.clone()
}

fn image_format(format: PictureFormat) -> ImageFormat {
    match format {
        PictureFormat::Png => ImageFormat::Png,
        PictureFormat::Jpeg => ImageFormat::Jpeg,
        PictureFormat::Gif => ImageFormat::Gif,
        PictureFormat::Webp => ImageFormat::Webp,
    }
}

fn image_of(picture: LichessPicture) -> Result<Image, String> {
    let bytes = STANDARD
        .decode(picture.base64)
        .map_err(|error| error.to_string())?;
    Ok(Image::from_bytes(image_format(picture.format), bytes))
}

impl RemoteImages {
    pub(crate) fn get(&self, url: &str) -> Option<Arc<Image>> {
        match self.images.get(url) {
            Some(State::Ready(image)) => Some(image.clone()),
            _ => None,
        }
    }

    pub(crate) fn want(&mut self, url: &str, cx: &mut Context<Self>) {
        if self.images.contains_key(url) {
            return;
        }
        self.images.insert(url.to_string(), State::Loading);
        let picture = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::LichessPicture {
                url: LichessPictureUrl::new(url.to_string())?,
            })
        }));
        let url = url.to_string();
        cx.spawn(async move |this, cx| {
            let read = picture
                .await
                .map_err(|error| format!("{error:#}"))
                .and_then(image_of)
                .map_err(|why| text::watch::the_picture_could_not_be_had_2(&url, &why));
            this.update(cx, |images, cx| {
                let state = read
                    .warn_on_err()
                    .map_or(State::Failed, |image| State::Ready(Arc::new(image)));
                images.images.insert(url, state);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
