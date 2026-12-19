use crate::prefs::ViewPreference;
use crate::theme::font;
use crate::theme::icon_size;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::{Sizable as _, WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;

use crate::assets::icon;
use crate::theme::Palette;
use crate::theme::font::TextRole as _;
use crate::updates::parse_version;

const NOTES: &str = include_str!("../WHATS_NEW.md");
const NEXT: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/whats_new.rs"));

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Release {
    pub version: String,
    pub date: Option<String>,
    pub summary: Option<String>,
    pub items: Vec<Item>,
}

impl Release {
    fn of(section: &kchess_delta::notes::Section) -> Release {
        Release::on(section, Platform::RUNNING)
    }

    fn on(section: &kchess_delta::notes::Section, platform: Platform) -> Release {
        Release {
            version: section.version.to_string(),
            date: section.date.map(str::to_string),
            summary: section.summary(),
            items: section.items_on(platform),
        }
    }

    pub(crate) fn from_body(version: &str, date: Option<&str>, body: &str) -> Release {
        Release::of(&kchess_delta::notes::Section {
            version,
            date,
            lines: body.lines().collect(),
        })
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.summary.is_none() && self.items.is_empty()
    }
}

pub(crate) use kchess_delta::notes::{Item, Kind, Platform};

pub(crate) fn parse(text: &str) -> Vec<Release> {
    kchess_delta::notes::sections(text)
        .into_iter()
        .filter(|section| section.release().is_some())
        .map(|section| Release::of(&section))
        .collect()
}

pub(crate) fn releases_up_to(text: &str, current: &str) -> Vec<Release> {
    let current = parse_version(current);
    let mut releases: Vec<Release> = parse(text)
        .into_iter()
        .filter(|release| parse_version(&release.version) <= current && !release.is_empty())
        .collect();
    releases.sort_by_key(|release| std::cmp::Reverse(parse_version(&release.version)));
    releases
}

pub(crate) fn to_show(
    text: &str,
    current: &str,
    seen: Option<&str>,
    profile_was_used: bool,
) -> Vec<Release> {
    let all = releases_up_to(text, current);
    match seen.map(parse_version) {
        Some(Some(seen)) => all
            .into_iter()
            .filter(|release| parse_version(&release.version).is_some_and(|v| v > seen))
            .collect(),
        Some(None) | None if profile_was_used || seen.is_some() => all
            .into_iter()
            .filter(|release| release.version == current)
            .collect(),
        _ => Vec::new(),
    }
}

pub(crate) fn releases() -> Vec<Release> {
    let mut releases = releases_up_to(NOTES, &crate::updates::current_version());
    if cfg!(debug_assertions)
        && let Ok(notes) = kchess_delta::notes::with_next(NOTES, NEXT)
        && let Some(next) = unreleased(&notes)
    {
        releases.insert(0, next);
    }
    releases
}

fn unreleased(text: &str) -> Option<Release> {
    kchess_delta::notes::section(text, kchess_delta::notes::UNRELEASED)
        .map(|section| Release::of(&section))
        .filter(|release| !release.is_empty())
}

pub(crate) fn on_start(window: &mut Window, cx: &mut App) {
    let current = crate::updates::current_version();
    let seen = crate::prefs::get(cx).whats_new_seen.clone();
    let behind = match (
        seen.as_deref().and_then(parse_version),
        parse_version(&current),
    ) {
        (Some(seen), Some(current)) => seen < current,
        _ => seen.as_deref() != Some(current.as_str()),
    };
    if !behind {
        return;
    }
    let shown = if crate::settings::frontend(cx).update_show_notes {
        to_show(NOTES, &current, seen.as_deref(), crate::prefs::used(cx))
    } else {
        Vec::new()
    };
    if !shown.is_empty() {
        let live = cx
            .try_global::<crate::online::OnlineHandle>()
            .is_some_and(|_| crate::online::live_game_on(cx));
        if live {
            return;
        }
        open_after_update(shown, window, cx);
    }
    crate::prefs::set(cx, ViewPreference::WhatsNewSeen(Some(current)));
}

pub(crate) fn open(window: &mut Window, cx: &mut App) {
    let releases = releases();
    crate::widgets::open_dialog(window, cx, move |dialog, window, cx| {
        let palette = *cx.global::<Palette>();
        let (width, room) = room(window, px(180.));
        dialog
            .title(text::app::WHATS_NEW)
            .w(width)
            .child(list(&releases, &palette, room))
    });
}

fn skip_box(cx: &App) -> Checkbox {
    Checkbox::new("whats-new-skip")
        .checked(!crate::settings::frontend(cx).update_show_notes)
        .label(text::app::DONT_SHOW_WHATS_NEW_WITH_UPDATES.text())
        .on_click(|checked, _, cx| {
            let show = !*checked;
            crate::settings::change(cx, move |s| s.frontend.update_show_notes = show);
        })
}

pub(crate) fn open_after_update(releases: Vec<Release>, window: &mut Window, cx: &mut App) {
    crate::widgets::open_dialog(window, cx, move |dialog, window, cx| {
        let palette = *cx.global::<Palette>();
        let (width, room) = room(window, px(240.));
        let footer = h_flex()
            .w_full()
            .gap(space::S)
            .child(skip_box(cx))
            .child(div().flex_1())
            .child(
                Button::new("whats-new-close")
                    .primary()
                    .small()
                    .label(text::app::CLOSE)
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            );
        dialog
            .title(text::app::WHATS_NEW)
            .w(width)
            .child(list(&releases, &palette, room))
            .footer(footer)
    });
}

pub(crate) fn open_before_update(
    version: String,
    releases: Vec<Release>,
    cost: Option<&'static str>,
    install: impl Fn(&mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let install = std::rc::Rc::new(install);
    crate::widgets::open_dialog(window, cx, move |dialog, window, cx| {
        let palette = *cx.global::<Palette>();
        let (width, room) = room(window, px(240.));
        let (install, version) = (install.clone(), version.clone());
        let footer = h_flex()
            .w_full()
            .gap(space::S)
            .child(skip_box(cx))
            .child(div().flex_1())
            .child(
                Button::new("whats-new-cancel")
                    .outline()
                    .small()
                    .label(text::CANCEL)
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .child(
                Button::new("whats-new-install")
                    .small()
                    .when(cost.is_some(), |button| button.danger())
                    .when(cost.is_none(), |button| button.primary())
                    .label(text::app::RESTART_AND_INSTALL)
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        crate::prefs::set(cx, ViewPreference::WhatsNewSeen(Some(version.clone())));
                        install(cx);
                    }),
            );
        dialog
            .title(text::app::WHATS_NEW)
            .w(width)
            .child(
                v_flex()
                    .gap(space::M)
                    .child(list(&releases, &palette, room))
                    .children(cost.map(|cost| {
                        div()
                            .id("whats-new-cost")
                            .test_support()
                            .aria_label(cost)
                            .text_size(font::BODY)
                            .text_color(palette.warning)
                            .child(cost)
                    })),
            )
            .footer(footer)
    });
}

fn room(window: &Window, chrome: Pixels) -> (Pixels, Pixels) {
    let viewport = window.viewport_size();
    let width = (viewport.width - px(64.))
        .clamp(px(320.), kchess_ui::dialog_size::DialogSize::Large.width());
    (width, (viewport.height - chrome).max(px(160.)))
}

fn date_label(date: &str) -> Option<String> {
    date.parse::<jiff::civil::Date>()
        .ok()
        .map(|date| crate::dates::date_format(date, kchess_ui::locale::Form::Date))
}

fn group_icon(kind: Kind, palette: &Palette) -> (&'static str, Hsla) {
    match kind {
        Kind::Added => ("circle-plus", palette.success),
        Kind::Changed => ("sliders-horizontal", palette.primary),
        Kind::Fixed => ("circle-check", palette.info),
    }
}

fn item_text(item: &Item) -> StyledText {
    let lead = item.title.as_ref().map_or(0, |title| title.len() + 2);
    let line = match &item.title {
        Some(title) => format!("{title}. {}", item.text),
        None => item.text.clone(),
    };
    let bold = HighlightStyle {
        font_weight: Some(FontWeight::MEDIUM),
        ..HighlightStyle::default()
    };
    StyledText::new(line).with_highlights((lead > 0).then_some((0..lead, bold)))
}

fn release_name(release: &Release) -> String {
    match kchess_delta::Version::parse(&release.version) {
        Some(_) => text::app::kchess_3(&release.version),
        None => release.version.clone(),
    }
}

fn release_block(index: usize, release: &Release, palette: &Palette) -> impl IntoElement + use<> {
    let text = |child: AnyElement| {
        div()
            .text_size(font::BODY)
            .line_height(relative(1.5))
            .text_color(palette.text)
            .child(child)
    };
    let groups = Kind::ALL.into_iter().filter_map(|kind| {
        let items: Vec<&Item> = release
            .items
            .iter()
            .filter(|item| item.kind == Some(kind))
            .collect();
        (!items.is_empty()).then(|| {
            let (name, color) = group_icon(kind, palette);
            v_flex()
                .gap(space::S)
                .child(
                    div()
                        .text_size(font::SMALL)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.text_muted)
                        .child(kind.heading()),
                )
                .children(items.into_iter().map(move |item| {
                    h_flex()
                        .items_start()
                        .gap(space::M_NUDGE)
                        .child(
                            div()
                                .flex_none()
                                .pt(space::XXS)
                                .child(icon(name).size(icon_size::MEDIUM).text_color(color)),
                        )
                        .child(text(item_text(item).into_any_element()).flex_1().min_w_0())
                }))
        })
    });
    let untitled = release.items.iter().filter(|item| item.kind.is_none());
    let name = release_name(release);
    v_flex()
        .id(("whats-new-release", index))
        .test_support()
        .aria_label(name.clone())
        .gap(space::M)
        .when(index > 0, |block| {
            block
                .pt(space::XL)
                .border_t_1()
                .border_color(palette.border)
        })
        .child(
            h_flex()
                .items_baseline()
                .gap(space::S)
                .child(
                    div()
                        .text_title()
                        .text_color(palette.highlighted)
                        .child(name),
                )
                .children(
                    release
                        .date
                        .as_deref()
                        .and_then(date_label)
                        .map(|date| crate::widgets::caption(date, palette)),
                ),
        )
        .children(release.summary.clone().map(|summary| {
            text(summary.clone().into_any_element())
                .id(("whats-new-summary", index))
                .test_support()
                .aria_label(summary)
        }))
        .children(groups)
        .children(untitled.map(|item| text(item_text(item).into_any_element())))
}

fn list(releases: &[Release], palette: &Palette, height: Pixels) -> impl IntoElement {
    v_flex()
        .id("whats-new")
        .max_h(height)
        .overflow_y_scroll()
        .gap(space::XL)
        .when(releases.is_empty(), |list| {
            list.child(
                div()
                    .text_size(font::BODY)
                    .text_color(palette.text_muted)
                    .child(text::app::NO_RELEASE_NOTES_IN_THIS_BUILD),
            )
        })
        .children(
            releases
                .iter()
                .enumerate()
                .map(|(index, release)| release_block(index, release, palette)),
        )
        .test_support()
}

#[cfg(test)]
mod tests {
    use super::{NEXT, NOTES, Platform, Release, date_label, parse, releases_up_to};

    const SPLIT: &str = "## 2026.12.2 (2026-12-20)\n\n\
         KChess for Linux now runs on more computers.\n\n\
         Mac App Store: Delete all data now removes everything.\n\n\
         ### Added\n\n\
         - The installer now asks where to install. *(Windows)*\n\n\
         ### Fixed\n\n\
         - Leaving Watch now cancels pending checks.\n\
         - The AppImage now runs on older Linux versions. *(Linux)*\n\n\
         ## 2026.12.1 (2026-12-16)\n\n\
         ### Fixed\n\n\
         - Game pictures now show their text without Arial. *(Linux)*\n";

    fn shown_on(platform: Platform) -> Release {
        let section = kchess_delta::notes::section(SPLIT, "2026.12.2").unwrap();
        Release::on(&section, platform)
    }

    fn texts(release: &Release) -> Vec<&str> {
        release
            .items
            .iter()
            .map(|item| item.text.as_str())
            .collect()
    }

    #[test]
    fn each_platform_shows_the_shared_notes_and_its_own() {
        let mac = shown_on(Platform::Mac);
        assert_eq!(
            mac.summary.as_deref(),
            Some("KChess for Linux now runs on more computers.")
        );
        assert_eq!(texts(&mac), ["Leaving Watch now cancels pending checks."]);
        let linux = shown_on(Platform::Linux);
        assert_eq!(linux.summary, mac.summary);
        assert_eq!(
            texts(&linux),
            [
                "Leaving Watch now cancels pending checks.",
                "The AppImage now runs on older Linux versions."
            ]
        );
        assert_eq!(
            texts(&shown_on(Platform::Windows)),
            [
                "The installer now asks where to install.",
                "Leaving Watch now cancels pending checks."
            ]
        );
    }

    #[test]
    fn a_release_with_nothing_for_this_platform_is_not_listed() {
        let listed: Vec<String> = releases_up_to(SPLIT, "2026.12.2")
            .into_iter()
            .map(|release| release.version)
            .collect();
        let expected: &[&str] = if Platform::RUNNING == Platform::Linux {
            &["2026.12.2", "2026.12.1"]
        } else {
            &["2026.12.2"]
        };
        assert_eq!(listed, expected);
    }

    #[test]
    fn a_releases_contributor_credits_stay_on_its_github_page() {
        let notes =
            "A summary.\n\n### Added\n\n- Something new.\n\n### Fixed\n\n- Something fixed.";
        let credited = format!(
            "{notes}\n\n## What's Changed\n\
             * Add themes by @someone in https://github.com/o/r/pull/1\n\n\
             ## New Contributors\n\
             * @someone made their first contribution in https://github.com/o/r/pull/1\n\n\
             **Full Changelog**: https://github.com/o/r/compare/v1...v2"
        );
        assert_eq!(
            Release::from_body("2026.12.0", None, &credited),
            Release::from_body("2026.12.0", None, notes)
        );
    }

    #[test]
    fn the_shipped_notes_are_well_formed() {
        assert_eq!(kchess_delta::notes::problems(NOTES), Vec::<String>::new());
        let next = kchess_delta::notes::with_next(NOTES, NEXT);
        assert_eq!(
            next.as_ref()
                .map(|notes| kchess_delta::notes::problems(notes)),
            Ok(Vec::new())
        );
        let all = parse(NOTES);
        for release in &all {
            assert!(
                release.date.as_deref().and_then(date_label).is_some(),
                "{} has a date",
                release.version
            );
        }
        let current = crate::updates::current_version();
        assert!(
            all.iter().any(|release| release.version == current),
            "WHATS_NEW.md has a section for {current}"
        );
    }

    #[test]
    fn the_next_releases_items_are_files_of_their_own() {
        let written = kchess_delta::notes::section(NOTES, kchess_delta::notes::UNRELEASED)
            .map(|section| section.items())
            .unwrap_or_default();
        assert!(
            written.is_empty(),
            "WHATS_NEW.md lists items under Unreleased: move each to a file of its own in \
             apps/gpui/whats-new/, named <name>.added.md, .changed.md or .fixed.md. {written:?}"
        );
        assert!(
            NEXT.iter()
                .all(|(name, _)| name.ends_with(".md") && *name != "README.md")
        );
    }
}
