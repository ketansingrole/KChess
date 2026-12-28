use super::{Feedback, Kind, OWN_DATABASE, Repertoire};
use crate::game::tree::comment_text;
use crate::prefs::ViewPreference;
use crate::theme::{Palette, radii};
use crate::voice::moves::{Access, BoardBar, board_bar, offered_grammar};
use crate::widgets::{self, Pill, Tone};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::direction::h_flex;
use kchess_ui::icon;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::font::TextRole as _;
use kchess_ui_nav::page::Page;
use shakmaty::Color;

const DUE_ROW: Pixels = px(24.);

impl Repertoire {
    fn games_button(&self, on_empty_page: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (_, yours, players) = self.sources.clone();
        let mut sources: Vec<(String, Option<String>)> = Vec::new();
        if yours {
            sources.push((OWN_DATABASE.to_string(), None));
        }
        sources.extend(players.into_iter().map(|(id, name)| (id, Some(name))));
        if sources.is_empty() {
            return None;
        }
        let colors = if on_empty_page {
            vec![Color::White, Color::Black]
        } else {
            vec![Self::color(cx)]
        };
        let page = cx.entity().downgrade();
        let button = Button::new("repertoire-from-games");
        let button = if on_empty_page {
            button.outline()
        } else {
            button.ghost()
        };
        Some(
            button
                .icon(icon("list-tree"))
                .label(text::practice::FROM_GAMES)
                .loading(self.making)
                .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                    let items = sources.iter().flat_map(|source| {
                        colors.iter().map(move |color| (source.clone(), *color))
                    });
                    items.fold(menu, |menu, ((database, name), color)| {
                        let whose = name
                            .clone()
                            .unwrap_or_else(|| text::PAGE_HISTORY.to_string());
                        let label = if on_empty_page {
                            let side = text::side_title(color);
                            text::practice::as_text(&whose, side)
                        } else {
                            whose
                        };
                        let icon_name = if name.is_some() {
                            "user-search"
                        } else {
                            "user"
                        };
                        let page = page.clone();
                        menu.item(PopupMenuItem::new(label).icon(icon(icon_name)).on_click(
                            move |_, window, cx| {
                                let (database, name) = (database.clone(), name.clone());
                                page.update(cx, |this, cx| {
                                    this.make_from_games(database, name, color, window, cx)
                                })
                                .ok();
                            },
                        ))
                    })
                })
                .into_any_element(),
        )
    }

    fn empty_actions(extra: Option<AnyElement>) -> impl IntoElement {
        h_flex()
            .gap(space::S)
            .flex_wrap()
            .justify_center()
            .child(
                Button::new("browse-openings")
                    .primary()
                    .label(text::practice::BROWSE_OPENINGS)
                    .on_click(|_, window, cx| {
                        kchess_ui_nav::shell::open(Page::Openings, window, cx)
                    }),
            )
            .child(
                Button::new("open-studies")
                    .outline()
                    .label(text::practice::OPEN_STUDIES)
                    .on_click(|_, window, cx| {
                        kchess_ui_nav::shell::open(Page::Studies, window, cx)
                    }),
            )
            .children(extra)
    }

    fn empty(
        title: &'static str,
        description: &'static str,
        extra: Option<AnyElement>,
        palette: &Palette,
    ) -> Div {
        widgets::empty_state(icon("book-marked"), title, description, palette)
            .py(space::XXXL)
            .child(Self::empty_actions(extra))
    }

    pub(super) fn opening_note(&self, drills_opening: bool, palette: &Palette) -> Option<Div> {
        (drills_opening && !self.preparing && !self.note.is_empty()).then(|| {
            div()
                .text_size(font::LARGE)
                .text_color(palette.text_muted)
                .child(self.note.clone())
        })
    }

    pub(super) fn line_banner(&self) -> Option<widgets::StatusBanner> {
        self.at.as_ref()?;
        match &self.feedback {
            Some(feedback) => Some(feedback_banner(feedback)),
            None => self.preparing.then(|| {
                feedback_banner(&Feedback {
                    kind: Kind::Info,
                    text: text::practice::LOADING_POPULAR_REPLIES.into(),
                    detail: None,
                })
            }),
        }
    }

    pub(super) fn due_or_loading(
        &self,
        drills_opening: bool,
        schedule: Option<String>,
        palette: &Palette,
    ) -> Option<Div> {
        let in_the_banner = self.at.is_some() && self.feedback.is_none();
        let loading = drills_opening && self.preparing && !in_the_banner;
        (drills_opening || schedule.is_some()).then(|| {
            h_flex()
                .min_h(DUE_ROW)
                .when(loading, |row| {
                    row.child(widgets::loading(
                        text::practice::LOADING_POPULAR_REPLIES,
                        palette,
                    ))
                })
                .children(schedule.map(|text| {
                    div()
                        .id("repertoire-due")
                        .test_support()
                        .aria_label(SharedString::from(text.clone()))
                        .text_size(font::LARGE)
                        .text_color(palette.text_muted)
                        .child(text)
                }))
        })
    }

    pub(super) fn tally(&self) -> String {
        let total = self.correct + self.wrong;
        text::practice::lines_finished_correct_wrong(
            self.lines,
            self.correct,
            self.wrong,
            &(if total == 0 {
                String::new()
            } else {
                format!(
                    " · {}%",
                    (f64::from(self.correct) * 100. / f64::from(total)).round()
                )
            }),
        )
    }

    pub(super) fn node_comment(&self) -> Option<String> {
        self.node().map(|node| {
            node.comments
                .iter()
                .flatten()
                .map(|comment| comment_text(comment))
                .filter(|text| !text.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        })
    }

    pub(super) fn render_nothing(
        &self,
        window: &Window,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let from_games = self.games_button(true, cx);
        div()
            .size_full()
            .px(kchess_ui_nav::play_layout::side_padding(window))
            .pt(space::XL)
            .child(widgets::card(palette).child(Self::empty(
                text::practice::NOTHING_TO_DRILL_YET.as_str(),
                text::practice::DRILL_AN_OPENING_OR_LINES_YOU.as_str(),
                from_games,
                palette,
            )))
            .into_any_element()
    }

    pub(super) fn with_board<E: ParentElement>(
        &self,
        board_column: E,
        drills_opening: bool,
        your_turn: bool,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> E {
        if self.at.is_some() {
            let entry = widgets::move_entry(&self.move_box.input, your_turn, palette);
            let (voice, voice_line) = board_bar(
                &self.voice,
                cx.entity().downgrade(),
                Access {
                    write: |this: &mut Self| &mut this.voice,
                    play: |this: &mut Self, uci, _, cx| this.play(uci, cx),
                },
                BoardBar {
                    id: "repertoire-voice",
                    hint: text::practice::SAY_E_FOUR_SHOW_MOVE_OR.as_str(),
                    active: your_turn,
                    listening: your_turn,
                    grammar: offered_grammar(&self.voice_offers(cx)),
                },
                cx,
            );
            board_column
                .child(crate::board::resizable(&self.board))
                .child(widgets::input_row(entry, voice))
                .children(voice_line)
                .children(self.move_box.message(palette))
        } else if !(drills_opening && self.preparing) {
            board_column.child(widgets::card(palette).child(Self::empty(
                text::practice::CHOOSE_A_REPERTOIRE.as_str(),
                text::practice::ITS_LINES_COME_BACK_FOR_REVIEW.as_str(),
                None,
                palette,
            )))
        } else {
            board_column
        }
    }

    pub(super) fn render_actions(
        &self,
        drills_opening: bool,
        your_turn: bool,
        due: usize,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let (databases, yours, players) = self.sources.clone();
        h_flex()
            .flex_wrap()
            .gap(space::S)
            .pt(space::M)
            .border_t_1()
            .border_color(palette.border)
            .child(
                Button::new("show-move")
                    .outline()
                    .icon(icon("lightbulb"))
                    .label(text::practice::SHOW_MOVE)
                    .disabled(!your_turn)
                    .on_click(cx.listener(|this, _, _, cx| this.show_answer(cx))),
            )
            .child(
                Button::new("restart-line")
                    .outline()
                    .icon(icon("rotate-ccw"))
                    .label(text::practice::RESTART_LINE)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.reviewing = false;
                        this.start_line(cx)
                    })),
            )
            .child(
                Button::new("review-due")
                    .outline()
                    .icon(icon("calendar-days"))
                    .label(text::practice::REVIEW_DUE_LINES)
                    .disabled(due == 0)
                    .on_click(cx.listener(|this, _, _, cx| this.review_due(cx))),
            )
            .child(
                Button::new("forget-mistakes")
                    .ghost()
                    .icon(icon("eraser"))
                    .label(text::practice::FORGET_MISTAKES)
                    .disabled(!self.has_misses(cx))
                    .on_click(cx.listener(|this, _, window, cx| this.clear_misses(window, cx))),
            )
            .when(!drills_opening, |actions| {
                let page = cx.entity().downgrade();
                let players = players.clone();
                actions.child(
                    Button::new("repertoire-check")
                        .ghost()
                        .icon(icon("circle-check"))
                        .label(text::practice::CHECK)
                        .disabled(self.roots.is_empty())
                        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                            check_items(menu, &page, (yours, databases), &players)
                        }),
                )
            })
            .children(self.games_button(false, cx))
            .when(drills_opening, |actions| {
                actions.child(
                    Button::new("save-opening")
                        .ghost()
                        .icon(icon("book-plus"))
                        .label(text::practice::SAVE_AS_STUDY)
                        .loading(self.saving)
                        .disabled(self.drill.is_none())
                        .on_click(cx.listener(|this, _, window, cx| this.save_opening(window, cx))),
                )
            })
    }
}

pub(super) fn panel_head(help: Popover, palette: &Palette, cx: &mut Context<Repertoire>) -> Div {
    h_flex()
        .items_start()
        .justify_between()
        .gap(space::S)
        .child(
            div()
                .text_label()
                .text_color(palette.highlighted)
                .child(text::practice::REPERTOIRE),
        )
        .child(
            h_flex()
                .gap(space::XS)
                .child(help)
                .child(widgets::view_toggles(cx)),
        )
}

pub(super) fn comment_note(text: String, palette: &Palette) -> Div {
    div()
        .px(space::M)
        .py(space::S_NUDGE)
        .border_start(px(2.))
        .border_color(crate::theme::tint(
            palette.primary,
            kchess_ui::theme::Tint::Heavy,
        ))
        .rounded_end(radii::BOX)
        .bg(palette.elevated)
        .text_size(font::BODY)
        .text_color(palette.toned)
        .child(text)
}

pub(super) fn help_popover(drills_opening: bool) -> Popover {
    let how = if drills_opening {
        text::practice::AFTER_THE_NAMED_LINE_YOU_PLAY
    } else {
        text::practice::KCHESS_ANSWERS_WITH_MOVES_FROM_YOUR
    };
    Popover::new("repertoire-help")
        .anchor(Anchor::TopRight)
        .trigger(
            Button::new("repertoire-help-button")
                .ghost()
                .small()
                .size(kchess_ui::widgets::ICON_TARGET)
                .icon(icon("circle-help"))
                .accessibility_label(text::practice::HOW_REPLIES_ARE_CHOSEN),
        )
        .content(move |_, _, _| {
            div()
                .max_w(px(288.))
                .p(space::M)
                .text_size(font::LARGE)
                .child(how)
        })
}

pub(super) fn color_pills(
    color: Color,
    palette: &Palette,
    cx: &Context<Repertoire>,
) -> impl IntoElement {
    widgets::pills(
        "repertoire-color",
        [text::SIDE_WHITE, text::SIDE_BLACK]
            .into_iter()
            .map(Pill::labelled)
            .collect(),
        usize::from(color == Color::Black),
        {
            let page = cx.entity().downgrade();
            move |index, _, cx| {
                crate::prefs::set(
                    cx,
                    ViewPreference::RepertoireColor(Some(if index == 1 {
                        Color::Black.into()
                    } else {
                        Color::White.into()
                    })),
                );
                page.update(cx, |page, cx| page.rebuild(cx)).ok();
            }
        },
        false,
        palette,
    )
}

fn feedback_banner(feedback: &Feedback) -> widgets::StatusBanner {
    widgets::StatusBanner::new(
        match feedback.kind {
            Kind::Ok | Kind::Done => Tone::Win,
            Kind::Wrong => Tone::Loss,
            Kind::Info => Tone::Plain,
        },
        match feedback.kind {
            Kind::Wrong => icon("x"),
            Kind::Info => icon("info"),
            Kind::Ok | Kind::Done => icon("check"),
        },
        feedback.text.clone().into(),
    )
    .when_some(
        feedback.detail.clone().map(SharedString::from),
        |banner, value| banner.detail(value),
    )
}

fn check_items(
    menu: PopupMenu,
    page: &WeakEntity<Repertoire>,
    (yours, databases): (bool, bool),
    players: &[(String, String)],
) -> PopupMenu {
    let (mine, theirs) = (page.clone(), page.clone());
    let menu = menu
        .when(yours, |menu| {
            menu.item(
                PopupMenuItem::new(text::practice::AGAINST_YOUR_GAMES)
                    .icon(icon("user"))
                    .on_click(move |_, window, cx| {
                        mine.update(cx, |this, cx| this.check_against_your_games(window, cx))
                            .ok();
                    }),
            )
        })
        .when(databases, |menu| {
            menu.item(
                PopupMenuItem::new(text::practice::AGAINST_DATABASES)
                    .icon(icon("database"))
                    .on_click(move |_, window, cx| {
                        theirs
                            .update(cx, |this, cx| this.check_against_databases(window, cx))
                            .ok();
                    }),
            )
        });
    let page_for_ratings = page.clone();
    let menu = menu.item(
        PopupMenuItem::new(text::practice::AGAINST_PLAYERS_AT_YOUR_RATING)
            .icon(icon("chart-column"))
            .on_click(move |_, window, cx| {
                page_for_ratings
                    .update(cx, |this, cx| this.check_against_a_rating(window, cx))
                    .ok();
            }),
    );
    players.iter().fold(menu, |menu, (database, name)| {
        let (page, database, name) = (page.clone(), database.clone(), name.clone());
        menu.item(
            PopupMenuItem::new(text::practice::against(&name))
                .icon(icon("user-search"))
                .on_click(move |_, window, cx| {
                    let (database, name) = (database.clone(), name.clone());
                    page.update(cx, |this, cx| {
                        this.check_against_player(database, name, window, cx)
                    })
                    .ok();
                }),
        )
    })
}
