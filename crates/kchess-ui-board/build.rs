use std::path::PathBuf;
use std::{env, fs};

use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg;

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Looks {
    boards: Vec<Board>,
    piece_sets: Vec<PieceSet>,
}

#[derive(serde::Deserialize)]
struct Board {
    image: Option<String>,
}

#[derive(serde::Deserialize)]
struct PieceSet {
    id: String,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let assets = PathBuf::from("../../apps/gpui/assets");
    #[expect(
        clippy::disallowed_methods,
        reason = "Cargo supplies OUT_DIR to build scripts through the environment"
    )]
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("previews");
    println!("cargo:rerun-if-changed=data/looks.json");
    let looks: Looks = serde_json::from_slice(&fs::read("data/looks.json")?)?;
    fs::create_dir_all(out.join("boards"))?;
    for board in looks.boards {
        if let Some(name) = board.image {
            let path = assets.join("boards").join(&name);
            println!("cargo:rerun-if-changed={}", path.display());
            image::open(path)?
                .resize_exact(192, 192, image::imageops::FilterType::Triangle)
                .save(out.join(format!("boards/{name}.png")))?;
        }
    }
    for set in looks.piece_sets {
        let folder = format!("pieces/{}", set.id);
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
