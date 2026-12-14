#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![warn(unreachable_pub)]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_types,
        reason = "tests write their fixtures as JSON"
    )
)]

use kchess_hack as _;

use kchess_ui::theme;
use kchess_ui_app::{loading, log, played, settings, timer};
use kchess_ui_board::{board, export, game, notation, sound, widgets};
use kchess_ui_data::game_db;
use kchess_ui_nav::play_layout;

use kchess_contracts::calls;
use kchess_contracts::check::{Bounded, Fen, Moves};
use kchess_contracts::types::{
    EngineLevel, LookupOptions, PositionLookup, PositionLookupKind, Speed,
};
use kchess_domain::training::clock::format_clock;
use kchess_domain::variant::{Setup, Variant};
use kchess_ui_app::log::ResultExt as _;
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::PageView;
use std::time::Instant;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Redo, Undo};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Disableable as _, IndexPath, Sizable as _, WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::Level;
use kchess_contracts::types::{HistoryKind, SessionDocument, SessionKind, Sessions};
use kchess_domain::color::ColorChoice;
use kchess_domain::games::archive::Identity;
use kchess_domain::training::engine_levels;
use kchess_ui::direction::h_flex;
use shakmaty::Color;

use crate::board::{BoardEvent, ChessBoard};
use crate::export::Exporter;
use crate::game::history::HistoryPlace;
use crate::game::played::PlayedGame;
use crate::game::session::{Resumes, SessionSaver};
use crate::game::surface::{self, Faces, MoveBox, Steps};
use crate::game::view;
use crate::play_layout::{PANEL_MAX, PANEL_MIN, PANEL_ZEN, PlayLayout};
use crate::played::PlayedHandle;
use crate::settings::SettingsHandle;
use crate::theme::{Palette, radii};
use kchess_domain::games::Host;
use kchess_domain::games::computer::{self, ComputerGame, Opponent};
use kchess_domain::games::human;
use kchess_games::computer::{
    Answer, ComputerContext, ComputerController, ComputerEffect, ComputerInput, ComputerRefusal,
    NewGame, Search,
};
use kchess_games::controller::{Controller as _, SessionId, Verdict};
use kchess_ui::icon;
use kchess_ui_app::core::AppCore;
use options::{Chosen, Current, GameOptions};
use search::new_session;
use widgets::{Side, Tone};

mod actions;
mod draw;
mod options;
mod page;
mod record;
mod search;
mod state;
#[cfg(test)]
mod tests;
mod voice;

#[derive(Clone, Copy, PartialEq)]
enum Engine {
    Checking,
    Ready,
    Missing,
}

type Deferred = Box<dyn FnOnce(&mut ComputerPage, &mut Window, &mut Context<ComputerPage>)>;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    TakeBack,
    Redo,
    Resign,
    NewGame,
    SwitchSides,
    Flip,
    CopyPgn,
    Review,
}

#[derive(Clone, Copy, PartialEq)]
enum Question {
    NewGame,
    Resign,
    SwitchSides,
    Options,
}

pub struct ComputerPage {
    session: ComputerController,
    end_sound: crate::sound::EndSound,
    board: Entity<ChessBoard>,
    exporter: Entity<Exporter>,
    level: Entity<SelectState<Vec<SharedString>>>,
    levels: Vec<EngineLevel>,
    moves: MoveBox,
    started: Instant,
    engine: Engine,
    engine_checks: crate::loading::Epoch,
    allowed: bool,
    saver: SessionSaver<ComputerPage>,
    search: Option<Task<()>>,
    ticker: Option<Task<()>>,
    low_time: crate::game::low_time::LowTime,
    faces: Faces<[Option<SharedString>; 2]>,
    error: Option<kchess_contracts::said::Said>,
    pending: Option<Chosen>,
    history: Option<HistoryPlace>,
    voice: kchess_ui_board::voice::moves::VoiceMoves,
    asked: Option<Question>,
    flipped: bool,
    layout: PlayLayout,
    focus: FocusHandle,
    wheel: view::Wheel,
    _subscriptions: Vec<Subscription>,
}

pub fn play_level(level: EngineLevel, color: ColorChoice, window: &mut Window, cx: &mut App) {
    kchess_ui_nav::shell::show::<ComputerPage>(window, cx, move |page, window, cx| {
        page.play_level(level, color, window, cx)
    });
}
