use crate::theme::font;
use crate::theme::icon_size;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::types::SettingsFields;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;

use super::{Phase, Updates, UpdatesHandle};
use crate::assets::icon;
use crate::theme::Palette;
use crate::theme::font::TextRole as _;
use crate::widgets::{self, Look};

pub(crate) fn restart_cost(cx: &App) -> Option<&'static str> {
    let live = cx
        .try_global::<crate::online::OnlineHandle>()
        .is_some_and(|_| crate::online::live_game_on(cx));
    if live {
        return Some(text::app::YOUR_LICHESS_GAME_IS_STILL_ON_2.as_str());
    }
    let run = crate::shell::view::<crate::pages::puzzles::PuzzlesPage>(cx)
        .is_some_and(|puzzles| puzzles.read(cx).run_going(cx));
    run.then_some(text::app::YOUR_PUZZLE_RUN_ENDS.as_str())
}

pub(crate) fn ask_restart(window: &mut Window, cx: &mut App) {
    let handle = cx.global::<UpdatesHandle>().0.clone();
    let version = handle.read(cx).version.clone().unwrap_or_default();
    let cost = restart_cost(cx);
    let notes = if crate::settings::frontend(cx).update_show_notes {
        handle.read(cx).notes()
    } else {
        Vec::new()
    };
    if !notes.is_empty() {
        let handle = handle.downgrade();
        crate::whats_new::open_before_update(
            version,
            notes,
            cost,
            move |cx| {
                handle.update(cx, |updates, cx| updates.install(cx)).ok();
            },
            window,
            cx,
        );
        return;
    }
    let variant = if cost.is_some() {
        ButtonVariant::Danger
    } else {
        ButtonVariant::Primary
    };
    crate::widgets::confirm(
        window,
        cx,
        variant,
        text::app::restart_and_install_kchess(&version),
        cost.unwrap_or(text::app::KCHESS_CLOSES_AND_REOPENS.as_str()),
        (text::app::RESTART_AND_INSTALL, text::CANCEL),
        move |_, cx| {
            handle.update(cx, |updates, cx| updates.install(cx));
        },
    );
}

#[derive(PartialEq)]
pub(crate) struct ButtonInputs {
    phase: Phase,
    live_game: bool,
    version: Option<String>,
    current: String,
    progress: Option<(u64, u64)>,
    error: Option<String>,
}

impl ButtonInputs {
    pub(crate) fn of(cx: &App) -> ButtonInputs {
        let updates = cx.global::<UpdatesHandle>().0.read(cx);
        ButtonInputs {
            phase: updates.phase,
            live_game: crate::online::live_game_on(cx),
            version: updates.version.clone(),
            current: updates.current.clone(),
            progress: updates.progress,
            error: updates.error.clone(),
        }
    }
}

pub(crate) fn title_bar_button(cx: &App) -> Option<impl IntoElement + use<>> {
    if crate::online::live_game_on(cx) {
        return None;
    }
    let handle = cx.global::<UpdatesHandle>().0.clone();
    let updates = handle.read(cx);
    let version = updates.version.clone()?;
    let from = updates.current.clone();
    let (label, tooltip) = match updates.phase {
        Phase::Available => (
            text::app::update_to(&version),
            text::app::download_kchess_you_have(&version, &from),
        ),
        Phase::Downloading => (
            match updates.progress {
                Some((received, total)) if total > 0 => {
                    text::app::updating((100 * received / total).min(100))
                }
                _ => text::app::UPDATING_2.into(),
            },
            text::app::downloading_kchess_you_have(&version, &from),
        ),
        Phase::Downloaded => (
            text::app::RESTART_TO_UPDATE.into(),
            text::app::kchess_is_ready_restart_now_or(&version),
        ),
        Phase::Error => (
            text::app::TRY_THE_UPDATE_AGAIN.into(),
            updates
                .error
                .clone()
                .unwrap_or_else(|| text::app::THE_UPDATE_COULD_NOT_FINISH.into()),
        ),
        _ => return None,
    };
    let phase = updates.phase;
    let installs = phase == Phase::Downloaded || updates.retries_install();
    let target = handle.downgrade();
    Some(
        crate::shell::over_title_bar(
            Button::new("update-button")
                .small()
                .when(phase == Phase::Downloaded, |button| button.primary())
                .when(phase == Phase::Error, |button| button.danger())
                .when(
                    !matches!(phase, Phase::Downloaded | Phase::Error),
                    |button| button.outline(),
                )
                .icon(icon(badge(phase).map_or("download", |(_, _, glyph)| glyph)))
                .label(label)
                .tooltip(tooltip)
                .disabled(phase == Phase::Downloading)
                .on_click(move |_, window, cx| {
                    if installs {
                        ask_restart(window, cx);
                    } else {
                        target.update(cx, |updates, cx| updates.download(cx)).ok();
                    }
                }),
        )
        .font_features(crate::widgets::tabular()),
    )
}

fn bytes(count: u64) -> String {
    widgets::format_bytes(count as f64)
}

fn badge(phase: Phase) -> Option<(&'static str, Look, &'static str)> {
    Some(match phase {
        Phase::UpToDate => (
            text::app::UP_TO_DATE.as_str(),
            Look::Success,
            "circle-check",
        ),
        Phase::Available => (
            text::app::UPDATE_AVAILABLE.as_str(),
            Look::Primary,
            "download",
        ),
        Phase::Downloading => (text::app::DOWNLOADING.as_str(), Look::Primary, "download"),
        Phase::Downloaded => (
            text::app::READY_TO_INSTALL.as_str(),
            Look::Primary,
            "rotate-cw",
        ),
        Phase::Installing => (text::app::INSTALLING.as_str(), Look::Primary, "rotate-cw"),
        Phase::Error => (
            text::app::UPDATE_FAILED.as_str(),
            Look::Error,
            "circle-alert",
        ),
        Phase::Disabled => (
            text::app::MANUAL_UPDATES.as_str(),
            Look::NeutralSoft,
            "hand",
        ),
        Phase::Store => (
            text::app::UPDATED_BY_THE_APP_STORE.as_str(),
            Look::NeutralSoft,
            "circle-check",
        ),
        Phase::Idle | Phase::Checking => return None,
    })
}

fn summary(updates: &Updates, settings: &SettingsFields) -> String {
    match updates.phase {
        Phase::Checking => text::app::CHECKING_FOR_UPDATES.into(),
        Phase::Downloading => match updates.progress {
            Some((received, total)) if total > 0 => text::app::download_progress(
                (100 * received / total).min(100),
                bytes(received),
                bytes(total),
            ),
            _ => text::app::PREPARING_DOWNLOAD.into(),
        },
        Phase::Downloaded if settings.frontend.update_install_on_quit => {
            text::app::INSTALLS_WHEN_YOU_QUIT_KCHESS_OR.into()
        }
        Phase::Downloaded => text::app::RESTART_KCHESS_TO_INSTALL.into(),
        Phase::Installing => text::app::INSTALLING_THE_UPDATE.into(),
        Phase::Disabled => text::app::THIS_INSTALLATION_CANNOT_UPDATE_ITSELF_DOWNLOAD.into(),
        Phase::Idle => text::app::NOT_CHECKED_YET.into(),
        _ => String::new(),
    }
}

pub(crate) fn card(about: Div, settings: &SettingsFields, palette: &Palette, cx: &App) -> Div {
    let handle = cx.global::<UpdatesHandle>().0.clone();
    let updates = handle.read(cx);
    let phase = updates.phase;
    let target = updates.version.clone().filter(|_| {
        matches!(
            phase,
            Phase::Available
                | Phase::Downloading
                | Phase::Downloaded
                | Phase::Installing
                | Phase::Error
        )
    });
    let mut line = summary(updates, settings);
    if let Some(checked) = updates.checked_at.filter(|_| target.is_none()) {
        if !line.is_empty() {
            line.push_str(" · ");
        }
        line.push_str(&text::app::checked(widgets::time_ago(
            checked as f64,
            kchess_games::now_ms() as f64,
        )));
    }
    let primary = primary_button(updates, target.is_some(), &handle);
    let check = (updates.can_check()
        && !matches!(
            phase,
            Phase::Downloaded | Phase::Downloading | Phase::Installing
        ))
    .then(|| {
        Button::new("update-check")
            .when(primary.is_some(), |button| button.ghost())
            .when(primary.is_none(), |button| button.outline())
            .icon(icon("refresh-cw"))
            .label(text::app::CHECK_FOR_UPDATES)
            .loading(phase == Phase::Checking)
            .disabled(phase == Phase::Checking)
            .on_click(act(&handle, |updates, cx| updates.check(cx)))
    });
    let head = update_head(updates, &line, target.is_some(), (primary, check), palette);
    let target_block = target.map(|version| target_block(updates, version, palette));
    widgets::card(palette)
        .gap(space::M)
        .child(head)
        .children(target_block)
        .children(updates.error.clone().map(|error| {
            h_flex()
                .gap(space::S)
                .text_size(font::BODY)
                .text_color(palette.error)
                .child(icon("circle-alert").size(icon_size::SMALL))
                .child(error)
        }))
        .child(about)
}

pub(crate) fn follow_settings(
    cx: &mut Context<crate::pages::settings::SettingsPage>,
) -> Vec<Subscription> {
    vec![
        cx.observe_global::<crate::background::Background>(|_, cx| cx.notify()),
        cx.observe(&cx.global::<UpdatesHandle>().0.clone(), |_, _, cx| {
            cx.notify()
        }),
    ]
}

pub(crate) fn can_check(cx: &App) -> bool {
    cx.global::<UpdatesHandle>().0.read(cx).can_check()
}

fn act(
    handle: &Entity<Updates>,
    run: fn(&mut Updates, &mut Context<Updates>),
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let handle = handle.downgrade();
    move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
        handle.update(cx, run).ok();
    }
}

fn primary_button(updates: &Updates, target: bool, handle: &Entity<Updates>) -> Option<Button> {
    match updates.phase {
        Phase::Available => Some(
            Button::new("update-download")
                .primary()
                .icon(icon("download"))
                .label(text::app::DOWNLOAD_UPDATE)
                .on_click(act(handle, |updates, cx| updates.download(cx))),
        ),
        Phase::Downloaded => Some(
            Button::new("update-install")
                .primary()
                .icon(icon("rotate-cw"))
                .label(text::app::RESTART_AND_INSTALL)
                .on_click(|_, window, cx| ask_restart(window, cx)),
        ),
        Phase::Error if updates.retries_install() => Some(
            Button::new("update-retry")
                .primary()
                .icon(icon("rotate-ccw"))
                .label(text::app::TRY_INSTALLING_AGAIN)
                .on_click(|_, window, cx| ask_restart(window, cx)),
        ),
        Phase::Error if target => Some(
            Button::new("update-retry")
                .primary()
                .icon(icon("rotate-ccw"))
                .label(text::app::TRY_DOWNLOADING_AGAIN)
                .on_click(act(handle, |updates, cx| updates.download(cx))),
        ),
        Phase::Disabled => Some({
            let page = updates.release_page();
            Button::new("update-releases")
                .primary()
                .icon(icon("external-link"))
                .label(text::app::GET_LATEST_RELEASE)
                .on_click(move |_, _, cx| cx.open_url(&page))
        }),
        _ => None,
    }
}

fn whats_new(palette: &Palette) -> impl IntoElement {
    crate::pages::settings::updates::link("whats-new-open", text::app::WHATS_NEW.as_str(), palette)
        .on_click(|_, window, cx| crate::whats_new::open(window, cx))
        .test_support()
}

fn release_notes(updates: &Updates, palette: &Palette) -> Stateful<Div> {
    let page = updates.release_page();
    crate::pages::settings::updates::link(
        "update-notes",
        text::app::RELEASE_NOTES.as_str(),
        palette,
    )
    .on_click(move |_, _, cx| cx.open_url(&page))
    .child(icon("arrow-up-right").size(icon_size::TINY))
}

fn update_head(
    updates: &Updates,
    line: &str,
    has_target: bool,
    (primary, check): (Option<Button>, Option<Button>),
    palette: &Palette,
) -> Div {
    h_flex()
        .gap(space::L)
        .flex_wrap()
        .child(img("icon.png").size(px(52.)).flex_none())
        .child(
            v_flex()
                .flex_auto()
                .min_w(px(200.))
                .gap(space::XS)
                .child(
                    h_flex()
                        .flex_wrap()
                        .gap(space::S)
                        .gap_y(space::XS)
                        .child(div().text_heading().text_color(palette.highlighted).child(
                            text::app::kchess_2(crate::updates::client_version(&updates.current)),
                        ))
                        .children(badge(updates.phase).map(|(label, look, glyph)| {
                            widgets::icon_badge(icon(glyph), label, look, palette)
                                .id("update-badge")
                                .test_support()
                                .role(Role::Status)
                                .aria_label(label)
                        })),
                )
                .child(
                    h_flex()
                        .gap(space::S)
                        .flex_wrap()
                        .text_size(font::BODY)
                        .text_color(palette.text_muted)
                        .when(!line.is_empty(), |row| row.child(line.to_string()))
                        .when(!has_target, |row| row.child(whats_new(palette))),
                ),
        )
        .child(h_flex().gap(space::S).children(primary).children(check))
}

fn target_block(updates: &Updates, version: String, palette: &Palette) -> Div {
    let percent = updates
        .progress
        .filter(|(_, total)| *total > 0)
        .map(|(received, total)| (received as f32 / total as f32).min(1.));
    v_flex()
        .gap(space::S)
        .pt(space::M)
        .border_t_1()
        .border_color(palette.border)
        .child(
            h_flex()
                .gap(space::S)
                .text_size(font::BODY)
                .child(widgets::badge(
                    updates.current.clone(),
                    Look::NeutralSoft,
                    palette,
                ))
                .child(icon("arrow-right").size(icon_size::SMALL))
                .child(widgets::badge(version, Look::Primary, palette)),
        )
        .child(
            h_flex()
                .gap(space::S)
                .text_size(font::SMALL)
                .text_color(palette.text_muted)
                .children(updates.released.as_ref().and_then(|date| {
                    crate::dates::written_date(date).map(|date| {
                        text::app::released(crate::dates::date_format(
                            date,
                            kchess_ui::locale::Form::Date,
                        ))
                    })
                }))
                .child(release_notes(updates, palette)),
        )
        .when(updates.phase == Phase::Downloading, |block| {
            block.child(widgets::progress_bar("update-progress", percent, palette))
        })
}
