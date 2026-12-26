use crate::direction::h_flex;
use crate::relabel::Placeholder as _;
use crate::space;
use crate::text::Message;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::v_flex;
use gpui_kit::*;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::InputState;

use crate::icon;
use crate::theme::elevation::{Elevate as _, Elevation};
use crate::theme::font::{self, TextRole as _};
use crate::theme::{Palette, icon_size, radii};
use crate::widgets::{self, Look, Pill, StatusBanner, Tone};

pub struct Sample {
    pub group: &'static str,
    pub name: &'static str,
    pub draw: fn(&Palette, &mut Window, &mut App) -> AnyElement,
}

pub struct Gallery {
    samples: Vec<Sample>,
}

impl Gallery {
    pub fn new(samples: Vec<Sample>) -> Gallery {
        Gallery { samples }
    }
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let mut column = v_flex()
            .id("gallery")
            .size_full()
            .overflow_y_scroll()
            .p(space::XXL)
            .gap(space::XL)
            .bg(palette.bg)
            .text_color(palette.text);
        let mut group = None;
        let mut groups = 0usize;
        for (index, sample) in self.samples.iter().enumerate() {
            if group != Some(sample.group) {
                group = Some(sample.group);
                column = column.child(
                    div()
                        .id(("group", groups))
                        .test_support()
                        .child(widgets::heading(sample.group, &palette)),
                );
                groups += 1;
            }
            column = column.child(
                v_flex()
                    .id(("sample", index))
                    .test_support()
                    .gap(space::S)
                    .child(widgets::hint(sample.name, &palette))
                    .child(
                        div()
                            .id(("drawn", index))
                            .test_support()
                            .child((sample.draw)(&palette, window, cx)),
                    ),
            );
        }
        column
    }
}

fn nothing(_: usize, _: &mut Window, _: &mut App) {}

fn tabs() -> Vec<(Option<gpui_kit::component::Icon>, SharedString)> {
    vec![
        (Some(icon("swords")), "Games".into()),
        (Some(icon("trophy")), "Tournaments".into()),
        (None, "Studies".into()),
    ]
}

fn pills() -> Vec<Pill> {
    let pill = |label: &'static str, badge: Option<&'static str>, disabled| Pill {
        icon: None,
        label: SharedString::new_static(label),
        badge: badge.map(SharedString::new_static),
        disabled,
    };
    vec![
        pill("All", None, false),
        pill("Rated", Some("12"), false),
        pill("Casual", None, false),
        pill("Correspondence", None, true),
    ]
}

pub fn samples() -> Vec<Sample> {
    [
        type_samples(),
        token_surface_samples(),
        text_samples(),
        badge_and_button_samples(),
        pill_samples(),
        input_samples(),
        dialog_samples(),
        status_samples(),
        surface_samples(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn text_samples() -> Vec<Sample> {
    vec![
        Sample {
            group: "Text",
            name: "Heading and hint",
            draw: |palette, _, _| {
                v_flex()
                    .gap(space::XS)
                    .child(widgets::heading("Recent games", palette))
                    .child(widgets::hint(
                        "Your last 20 games on this computer.",
                        palette,
                    ))
                    .into_any_element()
            },
        },
        Sample {
            group: "Text",
            name: "Section title with a count",
            draw: |palette, _, _| {
                widgets::section_title("Studies", Some("12".into()), palette).into_any_element()
            },
        },
        Sample {
            group: "Text",
            name: "Dotted details",
            draw: |_, _, _| widgets::dotted(["3+2", "Rated", "Blitz"]).into_any_element(),
        },
    ]
}

fn badge_and_button_samples() -> Vec<Sample> {
    vec![
        Sample {
            group: "Badges",
            name: "Every look",
            draw: |palette, _, _| {
                let looks = [
                    ("Won", Look::Success),
                    ("Lost", Look::Error),
                    ("Low time", Look::Warning),
                    ("New", Look::Primary),
                    ("Live", Look::Info),
                    ("Casual", Look::NeutralSoft),
                    ("Draft", Look::NeutralSubtle),
                ];
                h_flex()
                    .flex_wrap()
                    .gap(space::S)
                    .children(
                        looks
                            .into_iter()
                            .map(|(label, look)| widgets::badge(label, look, palette)),
                    )
                    .into_any_element()
            },
        },
        Sample {
            group: "Badges",
            name: "With an icon",
            draw: |palette, _, _| {
                widgets::icon_badge(icon("trophy"), "Arena", Look::Primary, palette)
                    .into_any_element()
            },
        },
        Sample {
            group: "Buttons",
            name: "Try again: in a failed load's place, beside other actions, in a line",
            draw: |_, _, _| {
                h_flex()
                    .gap(space::S)
                    .child(widgets::try_again("gallery-try-again"))
                    .child(widgets::try_again_beside("gallery-try-again-beside"))
                    .child(widgets::try_again_inline("gallery-try-again-inline"))
                    .into_any_element()
            },
        },
        Sample {
            group: "Buttons",
            name: "Text buttons: Show all, Show more, Show less",
            draw: |_, _, _| {
                h_flex()
                    .gap(space::S)
                    .child(widgets::text_button("gallery-show-all").label("Show all"))
                    .child(widgets::text_button("gallery-show-more").label("Show more"))
                    .child(widgets::text_button("gallery-show-less").label("Show less"))
                    .into_any_element()
            },
        },
    ]
}

fn pill_samples() -> Vec<Sample> {
    vec![
        Sample {
            group: "Pills",
            name: "Tabs",
            draw: |palette, _, _| {
                let tabs = tabs()
                    .into_iter()
                    .enumerate()
                    .map(|(index, (glyph, label))| (index, glyph, label))
                    .collect();
                widgets::pill_tabs("gallery-tabs", tabs, 0, nothing, palette).into_any_element()
            },
        },
        Sample {
            group: "Pills",
            name: "A setting's choices",
            draw: |palette, _, _| {
                widgets::setting_pills("gallery-setting", tabs(), 1, nothing, palette)
                    .into_any_element()
            },
        },
        Sample {
            group: "Pills",
            name: "Compact, with a count and a disabled choice",
            draw: |palette, _, _| {
                widgets::pills("gallery-pills", pills(), 1, nothing, true, palette)
                    .into_any_element()
            },
        },
        Sample {
            group: "Pills",
            name: "In a header",
            draw: |palette, _, _| {
                widgets::header_pills("gallery-header", pills(), 0, nothing, palette)
                    .into_any_element()
            },
        },
        Sample {
            group: "Pills",
            name: "Wrapping",
            draw: |palette, _, _| {
                widgets::wrapping_pills("gallery-wrapping", pills(), 2, nothing, palette)
                    .into_any_element()
            },
        },
    ]
}

fn status_samples() -> Vec<Sample> {
    vec![
        Sample {
            group: "Status",
            name: "Banners in every tone",
            draw: |_, _, _| {
                let banner = |tone, glyph, title: &'static str| {
                    StatusBanner::new(tone, icon(glyph), SharedString::new_static(title))
                };
                v_flex()
                    .gap(space::S)
                    .child(StatusBanner::turn("White to move".into()))
                    .child(
                        banner(Tone::Plain, "circle-dot", "Waiting for your opponent").busy(true),
                    )
                    .child(
                        banner(Tone::Win, "trophy", "You won")
                            .detail("Checkmate · +8 rating".into()),
                    )
                    .child(banner(Tone::Loss, "flag", "You lost").detail("On time".into()))
                    .child(banner(Tone::Alert, "terminal", "Connection lost"))
                    .into_any_element()
            },
        },
        Sample {
            group: "Status",
            name: "Loading and a failure to retry",
            draw: |palette, _, _| {
                v_flex()
                    .gap(space::S)
                    .child(widgets::loading("Loading games…", palette))
                    .child(widgets::retry_line(
                        "gallery-retry",
                        "The games could not be loaded.",
                        palette.error,
                        |_, _, _| {},
                    ))
                    .into_any_element()
            },
        },
        Sample {
            group: "Status",
            name: "Spinners beside a caption, beside text and for a page",
            draw: |_, _, _| {
                h_flex()
                    .gap(space::L)
                    .items_center()
                    .children(
                        [
                            widgets::SpinnerSize::BesideCaption,
                            widgets::SpinnerSize::BesideText,
                            widgets::SpinnerSize::Page,
                        ]
                        .map(widgets::spinner),
                    )
                    .into_any_element()
            },
        },
        Sample {
            group: "Status",
            name: "A card loading its rows",
            draw: |palette, _, _| {
                widgets::card(palette)
                    .gap(space::S)
                    .child(widgets::heading("Recent games", palette))
                    .child(widgets::loading_rows(
                        "gallery-loading-rows",
                        "Loading games…",
                        3,
                        palette,
                    ))
                    .into_any_element()
            },
        },
        Sample {
            group: "Status",
            name: "A page loading its cards",
            draw: |palette, _, _| {
                widgets::loading_cards("gallery-loading-cards", "Loading insights…", 2, palette)
                    .into_any_element()
            },
        },
    ]
}

fn surface_samples() -> Vec<Sample> {
    vec![
        Sample {
            group: "Surfaces",
            name: "Card and side panel",
            draw: |palette, _, _| {
                h_flex()
                    .gap(space::L)
                    .items_start()
                    .child(
                        widgets::card(palette)
                            .w(px(240.))
                            .child(widgets::heading("A card", palette)),
                    )
                    .child(
                        widgets::side_panel(palette)
                            .w(px(240.))
                            .child(widgets::heading("A side panel", palette))
                            .child(widgets::hint("Its parts stack.", palette)),
                    )
                    .into_any_element()
            },
        },
        Sample {
            group: "Surfaces",
            name: "Empty state",
            draw: |palette, _, _| {
                widgets::empty_state(
                    icon("book-open"),
                    "No studies yet",
                    "Import a PGN to start one.",
                    palette,
                )
                .into_any_element()
            },
        },
        Sample {
            group: "Results",
            name: "A result row",
            draw: |palette, _, _| {
                widgets::result_row("As White", None, (12., 3., 5.), palette).into_any_element()
            },
        },
    ]
}

fn type_samples() -> Vec<Sample> {
    vec![
        Sample {
            group: "Tokens",
            name: "Type scale (theme::font)",
            draw: |palette, _, _| {
                let steps = [
                    ("Caption", font::CAPTION),
                    ("Small", font::SMALL),
                    ("Body", font::BODY),
                    ("Large", font::LARGE),
                    ("Title", font::TITLE),
                    ("Heading", font::HEADING),
                    ("Display", font::DISPLAY),
                    ("Hero", font::HERO),
                ];
                v_flex()
                    .gap(space::XS)
                    .children(steps.into_iter().map(|(name, size)| {
                        h_flex()
                            .gap(space::M)
                            .items_center()
                            .child(div().w(px(120.)).child(widgets::caption(
                                format!("{name} {}", f32::from(size)),
                                palette,
                            )))
                            .child(div().text_size(size).child("Knight to f3"))
                    }))
                    .into_any_element()
            },
        },
        Sample {
            group: "Tokens",
            name: "Text roles (theme::font::TextRole)",
            draw: |_, _, _| {
                v_flex()
                    .gap(space::XS)
                    .child(div().text_label().child("Label: a row's or a card's name"))
                    .child(div().text_title().child("Title: a card's heading"))
                    .child(div().text_heading().child("Heading: a page's heading"))
                    .child(div().text_display().child("1500"))
                    .into_any_element()
            },
        },
        Sample {
            group: "Tokens",
            name: "Spacing (space)",
            draw: |palette, _, _| {
                v_flex()
                    .gap(space::XS)
                    .children(space::STEPS.into_iter().map(|step| {
                        h_flex()
                            .gap(space::M)
                            .items_center()
                            .child(
                                div()
                                    .w(px(40.))
                                    .child(widgets::caption(f32::from(step).to_string(), palette)),
                            )
                            .child(div().w(step).h(space::S).bg(palette.primary))
                    }))
                    .into_any_element()
            },
        },
    ]
}

fn token_surface_samples() -> Vec<Sample> {
    vec![
        Sample {
            group: "Tokens",
            name: "Corner radii and elevation",
            draw: |palette, _, _| {
                let tile = |name: &'static str| {
                    v_flex()
                        .size(px(96.))
                        .items_center()
                        .justify_center()
                        .border_1()
                        .border_color(palette.border)
                        .bg(palette.elevated)
                        .child(widgets::caption(name, palette))
                };
                h_flex()
                    .gap(space::L)
                    .child(tile("Small").rounded(radii::SMALL))
                    .child(tile("Box").rounded(radii::BOX))
                    .child(
                        tile("Raised")
                            .rounded(radii::BOX)
                            .elevate(Elevation::Raised, palette),
                    )
                    .child(
                        tile("Overlay")
                            .rounded(radii::BOX)
                            .elevate(Elevation::Overlay, palette),
                    )
                    .into_any_element()
            },
        },
        Sample {
            group: "Tokens",
            name: "Icon sizes (theme::icon_size)",
            draw: |_, _, _| {
                h_flex()
                    .gap(space::L)
                    .items_end()
                    .children(
                        [
                            icon_size::TINY,
                            icon_size::SMALL,
                            icon_size::MEDIUM,
                            icon_size::NAV,
                            icon_size::LARGE,
                            icon_size::XL,
                            icon_size::HUGE,
                        ]
                        .map(|size| icon("trophy").size(size)),
                    )
                    .into_any_element()
            },
        },
        Sample {
            group: "Tokens",
            name: "Colour roles (Palette)",
            draw: |palette, _, _| {
                let roles = [
                    ("bg", palette.bg),
                    ("elevated", palette.elevated),
                    ("accented", palette.accented),
                    ("border", palette.border),
                    ("border_accented", palette.border_accented),
                    ("text", palette.text),
                    ("highlighted", palette.highlighted),
                    ("toned", palette.toned),
                    ("text_muted", palette.text_muted),
                    ("dimmed", palette.dimmed),
                    ("inverted", palette.inverted),
                    ("primary", palette.primary),
                    ("success", palette.success),
                    ("warning", palette.warning),
                    ("error", palette.error),
                    ("info", palette.info),
                    ("win", palette.win),
                    ("loss", palette.loss),
                ];
                h_flex()
                    .flex_wrap()
                    .gap(space::S)
                    .children(roles.into_iter().map(|(name, color)| {
                        v_flex()
                            .w(px(104.))
                            .gap(space::XS)
                            .child(
                                div()
                                    .h(space::XXXL)
                                    .rounded(radii::SMALL)
                                    .border_1()
                                    .border_color(palette.border)
                                    .bg(color),
                            )
                            .child(widgets::caption(name, palette))
                    }))
                    .into_any_element()
            },
        },
    ]
}

fn input_samples() -> Vec<Sample> {
    vec![
        Sample {
            group: "Inputs",
            name: "Search field",
            draw: |_, window, cx| {
                let state = window.use_keyed_state("gallery-search", cx, |window, cx| {
                    InputState::new(window, cx).placeholder_in_language(
                        Message::verbatim("Search games"),
                        window,
                        cx,
                    )
                });
                widgets::search_input(&state, "Search games").into_any_element()
            },
        },
        Sample {
            group: "Inputs",
            name: "Secret field",
            draw: |_, window, cx| {
                let state = window.use_keyed_state("gallery-secret", cx, |window, cx| {
                    InputState::new(window, cx).masked(true)
                });
                widgets::secret_input(&state, "Entry code", cx).into_any_element()
            },
        },
    ]
}

fn dialog_samples() -> Vec<Sample> {
    vec![Sample {
        group: "Dialogs",
        name: "A dialog's footer: what went wrong, then its buttons in the platform's order",
        draw: |palette, _, _| {
            widgets::card(palette)
                .gap(space::L)
                .elevate(Elevation::Overlay, palette)
                .child(widgets::heading("Rename database", palette))
                .child(widgets::hint(
                    "A database's name is how Quick Pick finds it.",
                    palette,
                ))
                .child(widgets::dialog_footer(
                    Some(("gallery-dialog-error", "That name is taken.".into())),
                    None,
                    [
                        Button::new("gallery-dialog-cancel")
                            .label("Cancel")
                            .into_any_element(),
                        Button::new("gallery-dialog-save")
                            .primary()
                            .label("Rename")
                            .into_any_element(),
                    ],
                    palette,
                ))
                .into_any_element()
        },
    }]
}

#[cfg(test)]
mod tests {
    use gpui_kit::AppContext as _;
    use gpui_kit::test::TestWindowExt as _;

    use super::{Gallery, samples};
    use crate::theme::{ThemeChoice, apply};
    use kchess_contracts::types::Appearance;

    #[gpui_kit::test]
    fn every_sample_draws_in_a_light_and_a_dark_theme(cx: &mut gpui_kit::TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(|cx| {
            cx.set_global(crate::theme::Palette::of(
                &crate::theme::colors(crate::theme::DEFAULT_THEME, &[], false),
                false,
            ))
        });
        let count = samples().len();
        let window = cx.add_window(|window, cx| {
            gpui_kit::component::Root::new(cx.new(|_| Gallery::new(samples())), window, cx)
        });
        for appearance in [Appearance::Light, Appearance::Dark] {
            let choice = ThemeChoice {
                appearance,
                light: "kchess".into(),
                dark: "kchess".into(),
                custom: Vec::new(),
            };
            cx.update_window(window.into(), |_, window, cx| {
                apply(window, cx, &choice);
                window.render_frame(cx);
                for index in 0..count {
                    let drawn = window.find(("drawn", index));
                    assert!(
                        drawn.bounds().size.height > gpui_kit::px(0.),
                        "{appearance:?}: sample {index} draws nothing"
                    );
                }
            })
            .unwrap();
        }
    }
}
