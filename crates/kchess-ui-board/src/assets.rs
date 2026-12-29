use std::borrow::Cow;

#[derive(rust_embed::RustEmbed)]
#[folder = "../../apps/gpui/assets"]
#[include = "boards/*"]
#[include = "pieces/**/*.svg"]
struct Files;

#[derive(rust_embed::RustEmbed)]
#[folder = "$OUT_DIR/previews"]
struct Previews;

pub fn preview(path: &str) -> String {
    format!("previews/{path}.png")
}

pub fn shared(path: &str) -> Option<Cow<'static, [u8]>> {
    if let Some(name) = path.strip_prefix("previews/") {
        return Previews::get(name).map(|file| file.data);
    }
    if let Some(picture) = crate::own_pictures::file(path) {
        return Some(Cow::Owned(picture.to_vec()));
    }
    Files::get(path).map(|file| file.data)
}

pub fn paths() -> impl Iterator<Item = Cow<'static, str>> {
    Files::iter().chain(Previews::iter().map(|name| Cow::Owned(format!("previews/{name}"))))
}
