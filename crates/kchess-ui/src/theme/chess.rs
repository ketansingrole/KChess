use gpui_kit::{BoxShadow, Hsla, Pixels, point, px, rgb, rgba};
use kchess_domain::theme::Rgb;

fn solid(hex: u32) -> Hsla {
    rgb(hex).into()
}

fn see_through(hex_and_alpha: u32) -> Hsla {
    rgba(hex_and_alpha).into()
}

pub mod fade {
    pub const COORDINATE: f32 = 0.8;
    pub const PROMOTION_PREMOVE: f32 = 0.6;
    pub const CAPTURED: f32 = 0.5;
    pub const RESIZE_GRIP: f32 = 0.55;
    pub const GHOST: f32 = 0.3;
    pub const EMPTY_POCKET: f32 = 0.25;
}

pub fn eval_white() -> Hsla {
    solid(0xf2f0ea)
}

pub fn eval_black() -> Hsla {
    solid(0x403d39)
}

pub fn eval_tick() -> Hsla {
    solid(0x68645e)
}

pub fn eval_middle() -> Hsla {
    see_through(0xd64f008c)
}

pub fn side_white() -> Hsla {
    solid(0xf4f4f4)
}

pub fn side_black() -> Hsla {
    solid(0x1c1c1c)
}

pub fn side_outline() -> Hsla {
    solid(0x6b6b6b)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Share {
    pub fill: Hsla,
    pub text: Hsla,
}

pub fn white_wins() -> Share {
    Share {
        fill: solid(0xf5f5f5),
        text: solid(0x222222),
    }
}

pub fn draws() -> Share {
    Share {
        fill: solid(0x9e9e9e),
        text: solid(0x1c1c1c),
    }
}

pub fn black_wins() -> Share {
    Share {
        fill: solid(0x333333),
        text: solid(0xeeeeee),
    }
}

pub fn light_square() -> Hsla {
    solid(0xf0d9b5)
}

pub fn dark_square() -> Hsla {
    solid(0xb58863)
}

pub fn square_shade() -> Hsla {
    gpui_kit::black().opacity(0.32)
}

pub fn light_square_text() -> Hsla {
    solid(0x3a2e1e)
}

pub fn brilliant() -> Hsla {
    solid(0x168c9c)
}

pub fn best() -> Hsla {
    solid(0x538425)
}

pub fn excellent() -> Hsla {
    solid(0x658443)
}

pub fn good() -> Hsla {
    solid(0x697f51)
}

pub fn good_move() -> Hsla {
    solid(0x22ac38)
}

pub fn interesting_move() -> Hsla {
    solid(0xea45d8)
}

pub fn novelty() -> Hsla {
    solid(0x2f6fbf)
}

pub fn checkmate() -> Hsla {
    solid(0xdf5353)
}

pub fn badge_text(fill: Hsla) -> Hsla {
    let [white, black] = [solid(0xffffff), solid(0x000000)];
    if contrast(white, fill) >= contrast(black, fill) {
        white
    } else {
        black
    }
}

fn contrast(a: Hsla, b: Hsla) -> f64 {
    let rgb = |color: Hsla| {
        let color = color.to_rgb();
        Rgb(
            f64::from(color.r) * 255.,
            f64::from(color.g) * 255.,
            f64::from(color.b) * 255.,
        )
    };
    rgb(a).contrast(rgb(b))
}

pub fn hint() -> Hsla {
    solid(0x16a34a)
}

pub fn hint_halo() -> Hsla {
    solid(0xffffff).opacity(0.8)
}

pub fn last_move() -> Hsla {
    see_through(0x9bc70069)
}

pub fn selected() -> Hsla {
    see_through(0x14551e80)
}

pub fn destination() -> Hsla {
    see_through(0x14551e80)
}

pub fn destination_corner() -> Hsla {
    see_through(0x1455004d)
}

pub fn destination_hover() -> Hsla {
    see_through(0x14551e4d)
}

pub fn premove() -> Hsla {
    see_through(0x141e5580)
}

pub fn premove_hover() -> Hsla {
    see_through(0x141e5533)
}

pub fn brush(name: &str) -> Hsla {
    solid(match name {
        "red" => 0x882020,
        "blue" => 0x003088,
        "yellow" => 0xe68f00,
        _ => 0x15781b,
    })
}

pub fn engine_arrow(best: bool) -> Hsla {
    if best { brush("blue") } else { solid(0x4a4a4a) }
}

pub struct CheckGlow {
    pub rim: Hsla,
    pub body: Hsla,
    pub core: Hsla,
}

pub fn check_glow() -> CheckGlow {
    CheckGlow {
        rim: solid(0xa90000),
        body: solid(0xe70000),
        core: solid(0xff0000),
    }
}

pub fn cursor() -> [Hsla; 2] {
    [solid(0x000000), solid(0xffffff)]
}

pub fn resize_grip() -> Hsla {
    solid(0x000000).opacity(0.45)
}

pub fn pocket_tile() -> Hsla {
    solid(0xc8c4be)
}

pub fn promotion_choice() -> Hsla {
    solid(0xb0b0b0)
}

pub fn promotion_disc(unit: Pixels, pointed: bool) -> Vec<BoxShadow> {
    let (blur, spread, color) = if pointed {
        (48., 8., solid(0xd64f00))
    } else {
        (25., 3., solid(0x808080))
    };
    vec![BoxShadow {
        color,
        offset: point(px(0.), px(0.)),
        blur_radius: unit * blur,
        spread_radius: unit * spread,
        inset: true,
    }]
}

pub fn over_board_text() -> Hsla {
    solid(0xffffff)
}

pub fn over_board_halo() -> Hsla {
    solid(0x000000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_explorer_s_shares_read_on_their_own_fill() {
        for share in [white_wins(), draws(), black_wins()] {
            let ratio = contrast(share.text, share.fill);
            assert!(ratio >= 4.5, "{share:?}: {ratio:.2}:1");
        }
    }

    #[test]
    fn a_badge_s_mark_reads_on_every_badge_colour_in_both_appearances() {
        let mut fills = vec![
            brilliant(),
            best(),
            excellent(),
            good(),
            good_move(),
            interesting_move(),
            novelty(),
            checkmate(),
        ];
        for dark in [false, true] {
            for judgment in ["inaccuracy", "mistake", "blunder"] {
                fills.push(super::super::judgment_color(judgment, dark));
            }
        }
        for fill in fills {
            let ratio = contrast(badge_text(fill), fill);
            assert!(ratio >= 4.5, "{fill:?}: {ratio:.2}:1");
        }
        assert_eq!(badge_text(eval_black()), solid(0xffffff));
        assert_eq!(badge_text(eval_white()), solid(0x000000));
    }

    #[test]
    fn the_eval_bar_keeps_white_above_black() {
        assert!(eval_white().l > eval_black().l);
        assert!(side_white().l > side_black().l);
    }
}
