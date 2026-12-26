use std::path::Path;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::v_flex;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_ui::direction::h_flex;
use kchess_ui::theme::font;
use kchess_ui::{space, text};
use kchess_ui_app::log::ResultExt as _;

use super::AnalysisPage;
use super::engine::{prefs_lines, search_status};
use crate::core::AppCore;
use crate::game::tree::format_eval;
use crate::prefs::ViewPreference;
use crate::settings::SettingsHandle;
use crate::theme::Palette;
use crate::widgets;

fn chosen_path(cx: &App) -> Option<String> {
    let settings = &cx.global::<SettingsHandle>().0.read(cx).settings;
    let path = settings.core.second_engine_path.clone();
    (!path.is_empty()).then_some(path)
}

fn name_of(path: &str) -> SharedString {
    Path::new(path)
        .file_stem()
        .map_or(path.into(), |stem| stem.to_string_lossy())
        .into_owned()
        .into()
}

fn on(cx: &App) -> bool {
    crate::prefs::get(cx).analysis_beside.unwrap_or(true)
}

fn switch(on: bool, page: &WeakEntity<AnalysisPage>, cx: &mut App) {
    crate::prefs::set(cx, ViewPreference::AnalysisBeside(Some(on)));
    page.update(cx, |page, cx| page.engine_changed(cx)).ok();
}

impl AnalysisPage {
    pub(super) fn second_engine(&self, cx: &App) -> Option<String> {
        chosen_path(cx).filter(|_| on(cx) && self.fairy_variant().is_none())
    }

    pub(super) fn render_second_engine(
        &self,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Option<AnyElement> {
        let name = name_of(&self.second_engine(cx)?);
        let beside = &self.search.beside;
        let update = self
            .engine
            .shown_beside(beside.update.as_ref(), &self.subject());
        let lines = update.map_or(&[][..], |update| update.lines.as_slice());
        let infinite = crate::prefs::get(cx).analysis_infinite.unwrap_or(false);
        let threat = self.threat_position().is_some();
        let status = match &beside.error {
            Some(error) => text::said(error),
            None => search_status(threat, update, infinite),
        };
        let score = format_eval(lines.first());
        let page = cx.entity().downgrade();
        let failed = beside.error.is_some();
        let head = h_flex()
            .gap(space::S)
            .text_size(font::SMALL)
            .child(
                div()
                    .id("second-engine-name")
                    .test_support()
                    .aria_label(name.clone())
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(name),
            )
            .child(
                div()
                    .id("second-engine-status")
                    .test_support()
                    .aria_label(status.clone())
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(font::CAPTION)
                    .font_features(widgets::tabular())
                    .text_color(if failed {
                        palette.error
                    } else {
                        palette.text_muted
                    })
                    .child(status),
            )
            .child(
                div()
                    .id("second-engine-score")
                    .test_support()
                    .aria_label(score.clone())
                    .flex_none()
                    .font_weight(FontWeight::MEDIUM)
                    .font_features(widgets::tabular())
                    .child(score),
            );
        let shown = (!failed).then(|| {
            crate::engine_view::engine_lines(
                crate::engine_view::EngineLines {
                    beside: true,
                    fen: &self.engine_fen(),
                    variant: self.root.variant(),
                    orientation: self.orientation,
                    lines,
                    wanted: prefs_lines(cx),
                    searching: beside.busy,
                    ended: None,
                },
                std::rc::Rc::new(move |pv: &[String], at, _: &mut Window, cx: &mut App| {
                    if !threat {
                        page.update(cx, |page, cx| page.play_line(pv, at, cx)).ok();
                    }
                }),
                palette,
                crate::notation::figurine(cx),
            )
        });
        Some(
            v_flex()
                .id("second-engine")
                .gap(space::XS)
                .child(head)
                .children(shown)
                .into_any_element(),
        )
    }
}

pub(super) fn choice(page: &WeakEntity<AnalysisPage>, cx: &App) -> AnyElement {
    let path = chosen_path(cx);
    let on = on(cx);
    let name = path.as_deref().map(name_of);
    let label = name
        .clone()
        .filter(|_| on)
        .unwrap_or_else(|| text::analysis::SECOND_ENGINE_OFF.text());
    let page = page.clone();
    Button::new("second-engine-choice")
        .outline()
        .small()
        .label(label.clone())
        .accessibility_label(SharedString::from(text::analysis::second_engine_2(&label)))
        .dropdown_menu(move |menu, _, _| {
            let set = |to: bool| {
                let page = page.clone();
                move |_: &ClickEvent, _: &mut Window, cx: &mut App| switch(to, &page, cx)
            };
            let menu = menu.item(
                PopupMenuItem::new(text::analysis::SECOND_ENGINE_OFF)
                    .checked(!on || name.is_none())
                    .on_click(set(false)),
            );
            let menu = match &name {
                Some(name) => menu.item(
                    PopupMenuItem::new(name.clone())
                        .checked(on)
                        .on_click(set(true)),
                ),
                None => menu,
            };
            let page = page.clone();
            menu.separator().item(
                PopupMenuItem::new(text::analysis::CHOOSE_AN_ENGINE_FILE)
                    .on_click(move |_, window, cx| choose(page.clone(), window, cx)),
            )
        })
        .into_any_element()
}

fn choose(page: WeakEntity<AnalysisPage>, window: &mut Window, cx: &mut App) {
    let chosen = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some(text::analysis::SECOND_ENGINE.into()),
    });
    // gpui-lints: allow(unguarded_answer) one file picker is open at a time, and each writes the file just chosen
    window
        .spawn(cx, async move |cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(path) = paths.first().map(|path| path.to_string_lossy().to_string()) else {
                return;
            };
            let Ok(trusted) = cx.update(|_, cx| {
                cx.global::<AppCore>()
                    .request(calls::TrustEnginePath { path: path.clone() })
            }) else {
                return;
            };
            trusted.await.log_err();
            let Ok(saved) = cx.update(|_, cx| {
                crate::settings::change(cx, move |settings| {
                    settings.core.second_engine_path = path;
                });
                crate::settings::flush(cx)
            }) else {
                return;
            };
            saved.await.warn_on_err();
            cx.update(|_, cx| switch(true, &page, cx)).ok();
        })
        .detach();
}
