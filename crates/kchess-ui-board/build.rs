use std::path::PathBuf;
use std::{env, fs};

use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let assets = PathBuf::from("../../apps/gpui/assets");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("previews");
    println!("cargo:rerun-if-changed=data/looks.json");
    let looks: serde_json::Value = serde_json::from_slice(&fs::read("data/looks.json")?)?;
    fs::create_dir_all(out.join("boards"))?;
    for board in looks["boards"].as_array().unwrap() {
        if let Some(name) = board["image"].as_str() {
            let path = assets.join("boards").join(name);
            println!("cargo:rerun-if-changed={}", path.display());
            image::open(path)?
                .resize_exact(192, 192, image::imageops::FilterType::Triangle)
                .save(out.join(format!("boards/{name}.png")))?;
        }
    }
    for set in looks["pieceSets"].as_array().unwrap() {
        let folder = format!("pieces/{}", set["id"].as_str().unwrap());
        fs::create_dir_all(out.join(&folder))?;
        for piece in ["wN", "bQ"] {
            let path = assets.join(&folder).join(format!("{piece}.svg"));
            println!("cargo:rerun-if-changed={}", path.display());
            let tree = usvg::Tree::from_data(
                &fs::read(path)?,
                &usvg::Options::default(),
                &usvg::Resolvers::default(),
            )?;
            let mut image = Pixmap::new(96, 96).unwrap();
            let scale =
                Transform::from_scale(96. / tree.size().width(), 96. / tree.size().height());
            resvg::render(&tree, scale, &mut image.as_mut());
            image.save_png(out.join(&folder).join(format!("{piece}.svg.png")))?;
        }
    }
    Ok(())
}
