#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![warn(unreachable_pub)]

use kchess_hack as _;

pub mod activity;
pub mod database_target;
pub mod downloads;
pub mod event_rows;
pub mod game_db;
pub mod game_db_list;
pub mod player_search;
pub mod puzzle_db;
pub mod rating_history;
pub mod room;

use kchess_ui::{chart, dates, theme, widgets};
use kchess_ui_app::{core, loading, network, prefs};
