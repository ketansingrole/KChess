pub mod board_vision;
pub mod clock;
pub mod data;
pub mod endgames;
pub mod engine_levels;
pub mod fsrs;
pub mod guess;
pub mod lessons;
pub mod openings;
pub mod puzzle;
pub mod repertoire_check;
pub mod repertoire_holes;
pub mod repertoire_lines;
pub mod repetition;
pub mod rush;
pub mod today;
pub mod uci_info;
pub mod visualise;

pub use clock::low_time_threshold;

use crate::js;

pub(crate) fn pad2(n: f64) -> String {
    let text = js::number_to_string(n);
    if text.len() < 2 {
        format!("0{text}")
    } else {
        text
    }
}

pub(crate) fn js_slice_end(len: usize, end: f64) -> usize {
    let end = if end.is_nan() { 0.0 } else { end.trunc() };
    let len = len as f64;
    if end < 0.0 {
        (len + end).max(0.0) as usize
    } else {
        end.min(len) as usize
    }
}
