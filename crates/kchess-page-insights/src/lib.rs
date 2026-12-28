#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![warn(unreachable_pub)]

use kchess_hack as _;

use futures::FutureExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::DatabaseId;
use kchess_contracts::types::{
    Blunders, DatabaseSource, EndgameRecord, EndgameReport, GameRecord, InsightsFilters,
    InsightsFiltersFields, InsightsQuery, InsightsQueryFields, InsightsReport, OpeningRecord,
    ProfileArea, Speed, StructureRecord, StructureReport, TacticsReport, TimeUseReport,
};
use kchess_domain::time_use::Phase;
use kchess_domain::variant::Variant;
use kchess_ui::direction::h_flex;
use kchess_ui::icon;
use kchess_ui::theme::{self, Palette};
use kchess_ui_app::accounts;
use kchess_ui_app::core::AppCore;
use kchess_ui_app::loading::Loading;
use kchess_ui_board::game::variant_label;
use kchess_ui_board::widgets::{self, Choice, KeyboardFocus as _, Pressable as _};
use kchess_ui_data::game_db::GameDbHandle;
use kchess_ui_nav::link::{Link, follow};
use kchess_ui_nav::page::{Page, PageView};
use kchess_ui_nav::play_layout::{Measured, PAGE_BOTTOM, PAGE_TOP, side_padding};

mod draw;
mod figures;
mod page;
mod sections;

#[cfg(test)]
mod tests;

type Choices = Entity<SelectState<Vec<Choice>>>;

pub struct InsightsPage {
    area: Measured,
    account: String,
    offered: Vec<(String, String)>,
    account_select: Choices,
    speed: Choices,
    period: Choices,
    rated: Choices,
    variant: Choices,
    variant_keys: Vec<String>,
    report: Option<InsightsReport>,
    loading: Loading,
    syncing: bool,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for InsightsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl PageView for InsightsPage {
    const PAGE: Page = Page::Insights;

    type Action = std::convert::Infallible;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        InsightsPage::new(window, cx)
    }

    fn shown(this: &Entity<Self>, again: bool, _window: &mut Window, cx: &mut App) {
        if !again {
            this.update(cx, |insights, cx| insights.shown(cx));
        }
    }
}
