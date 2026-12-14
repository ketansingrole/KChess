#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![warn(unreachable_pub)]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_types,
        reason = "tests write their fixtures as JSON"
    )
)]

use kchess_hack as _;

pub mod analysis;
pub mod broadcast;
pub mod computer;
pub mod controller;
pub mod drill;
mod evaluations;
pub mod history;
pub mod local;
pub mod puzzle;
pub mod rush;
#[cfg(any(test, feature = "test-support"))]
pub mod sim;
pub mod watch;

use kchess_domain::color::ColorChoice;
use shakmaty::Color;

pub fn random_unit() -> Result<f64, String> {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).map_err(|error| format!("No random numbers: {error}"))?;
    Ok((u64::from_le_bytes(bytes) >> 11) as f64 / (1u64 << 53) as f64)
}

pub fn random_chess960() -> Result<i64, String> {
    Ok(((random_unit()? * 960.) as i64).min(959))
}

pub fn draw_color(choice: ColorChoice) -> Result<Color, String> {
    Ok(match choice {
        ColorChoice::White => Color::White,
        ColorChoice::Black => Color::Black,
        ColorChoice::Random if random_unit()? < 0.5 => Color::White,
        ColorChoice::Random => Color::Black,
    })
}

pub use kchess_host::now_ms;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_side_asked_for_is_played_and_random_draws_either() {
        assert_eq!(draw_color(ColorChoice::White), Ok(Color::White));
        assert_eq!(draw_color(ColorChoice::Black), Ok(Color::Black));
        assert!(draw_color(ColorChoice::Random).is_ok());
    }
}
