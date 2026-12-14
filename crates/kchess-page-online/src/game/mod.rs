mod actions;
mod connection;
mod notices;
mod panel;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::hover_card::HoverCard;
use gpui_kit::component::{Disableable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::h_flex;
use shakmaty::Color;

use super::OnlinePage;
use crate::play_layout::{PANEL_MAX, PANEL_MIN, panel_style};
use crate::settings::SettingsHandle;
use crate::state::{OnlineHandle, OnlineState, Phase};
use crate::theme::{Palette, radii};
use crate::widgets::Pressable as _;
use crate::widgets::{self, KeyboardFocus as _, Side, Tone};
use kchess_contracts::ErrorKind;
use kchess_contracts::types::{DeclineReason, OnlineAction, OnlinePhase};
use kchess_domain::online_game::model::{GameFacts, Offer};
use kchess_domain::result::GameResult;
use kchess_ui::icon;
use kchess_ui_board::game::played::PlayedGame;
use kchess_ui_board::game::surface::{self, Steps};
use kchess_ui_board::game::view;
use kchess_ui_nav::link::{Link, follow};

pub(crate) fn can_play(online: &OnlineState) -> bool {
    online.phase() == Phase::Playing && online.view_ply.is_none()
}

fn action(name: OnlineAction) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |_, _, cx| crate::state::handle(cx).update(cx, |online, cx| online.action(name, cx))
}

pub(crate) use actions::{LiveAction, live_actions, run_live_action};
pub(crate) use connection::connection_lost;
