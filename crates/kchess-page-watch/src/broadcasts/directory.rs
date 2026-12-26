use super::organise::Filter;
use super::{
    CARD_MIN, GRID_GAP, ROW_GAP, ROW_MIN, Section, THUMB_WIDTH, organise, shows_load_error,
    status_line, timing,
};
use crate::WatchPage;
use crate::theme::{Palette, radii};
use crate::widgets::Pressable as _;
use crate::widgets::{self, KeyboardFocus as _};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::types::{BroadcastSection, BroadcastSummary};
use kchess_ui::direction::h_flex;
use kchess_ui::icon;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::font::TextRole as _;
use kchess_ui::theme::icon_size;
use kchess_ui_nav::play_layout::side_padding;

fn live_round(item: &BroadcastSummary) -> Option<String> {
    item.round_id.clone().filter(|_| item.ongoing)
}

impl WatchPage {
    fn directory_sections(&self, searching: bool) -> Vec<Section> {
        let broadcasts = &self.broadcasts;
        if searching {
            vec![(
                None,
                text::watch::SEARCH_RESULTS,
                broadcasts.results.clone(),
            )]
        } else if broadcasts.directory.filter == Filter::Mine {
            let mine = broadcasts.directory.mine();
            if mine.is_empty() {
                Vec::new()
            } else {
                vec![(
                    Some(BroadcastSection::Past),
                    text::watch::YOUR_BROADCASTS,
                    mine,
                )]
            }
        } else {
            let list = match broadcasts.directory.filter {
                Filter::Official => broadcasts.directory.official().cloned(),
                _ => broadcasts.list.clone(),
            }
            .unwrap_or_default();
            [
                (BroadcastSection::Active, text::watch::LIVE_NOW),
                (BroadcastSection::Upcoming, text::watch::COMING_UP),
                (BroadcastSection::Past, text::watch::RECENTLY_FINISHED),
            ]
            .into_iter()
            .map(|(key, title)| {
                (
                    Some(key),
                    title,
                    list.iter()
                        .filter(|item| item.section == key)
                        .cloned()
                        .collect::<Vec<_>>(),
                )
            })
            .filter(|(_, _, items)| !items.is_empty())
            .collect()
        }
    }

    fn directory_head(&self, cx: &mut Context<Self>) -> Div {
        let broadcasts = &self.broadcasts;
        h_flex()
            .justify_between()
            .flex_wrap()
            .gap(space::M)
            .child(
                div()
                    .text_heading()
                    .child(text::watch::TOURNAMENT_BROADCASTS),
            )
            .child(
                h_flex()
                    .gap(space::S)
                    .when(organise::account(cx).is_some(), |row| {
                        row.child(self.new_broadcast_button(cx))
                    })
                    .child(div().w(px(300.)).child(widgets::search_input(
                        &broadcasts.query,
                        text::watch::SEARCH_BROADCASTS,
                    ))),
            )
    }

    fn alert_error(&self, palette: &Palette) -> Option<AnyElement> {
        self.broadcasts.alert_error.as_ref().map(|error| {
            div()
                .id("broadcast-alert-error")
                .test_support()
                .text_size(font::BODY)
                .text_color(palette.error)
                .child(text::said(error))
                .into_any_element()
        })
    }

    fn filter_progress(
        &self,
        searching: bool,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Vec<AnyElement> {
        let directory = &self.broadcasts.directory;
        if searching || directory.filter == Filter::Top {
            return Vec::new();
        }
        let filter = directory.filter;
        let loading = directory.busy().then(|| {
            widgets::loading(text::watch::READING_THE_BROADCASTS, palette).into_any_element()
        });
        let error = directory.error().map(|error| {
            widgets::retry_line(
                "broadcasts-filter-retry",
                error,
                palette.error,
                cx.listener(move |this, _, _, cx| this.choose_filter(filter, cx)),
            )
            .into_any_element()
        });
        loading.into_iter().chain(error).collect()
    }

    pub(super) fn directory(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let broadcasts = &self.broadcasts;
        let searching = !broadcasts.query.read(cx).value().trim().is_empty();
        let sections = self.directory_sections(searching);
        let content_width = self.layout.width(window) - side_padding(window) * 2.;
        let disabled = Self::playing_own_game(cx);
        let now = kchess_games::now_ms() as f64;
        let status = status_line(
            searching,
            broadcasts.searching.busy(),
            broadcasts.loading.busy(),
            broadcasts.results.is_empty(),
            broadcasts.searching.error().is_some(),
        );
        let mut index = 0usize;
        v_flex()
            .gap(space::XL)
            .child(self.directory_head(cx))
            .when(!searching, |body| {
                body.child(self.filter_pills(cx, palette))
            })
            .children(self.filter_progress(searching, cx, palette))
            .when(
                !searching && broadcasts.directory.filter == Filter::Mine,
                |body| body.children(self.mine_notice(cx, palette)),
            )
            .children(broadcasts.searching.error().map(|error| {
                div()
                    .text_size(font::BODY)
                    .text_color(palette.error)
                    .child(error)
            }))
            .children(status.map(|(status, loading)| {
                if loading {
                    widgets::loading(status, palette)
                } else {
                    widgets::hint(status, palette)
                }
            }))
            .when(
                broadcasts.directory.filter == Filter::Top
                    && shows_load_error(searching, broadcasts.loading.error().is_some()),
                |body| {
                    body.child(widgets::retry_line(
                        "broadcasts-retry",
                        broadcasts.loading.error().unwrap_or_default(),
                        palette.error,
                        cx.listener(|this, _, _, cx| this.broadcasts.load(cx)),
                    ))
                },
            )
            .children(self.alert_error(palette))
            .when(
                !searching && !self.broadcasts.alerts(cx).is_empty(),
                |body| body.child(self.alert_list(content_width, cx, palette)),
            )
            .children(sections.into_iter().map(|(section, title, items)| {
                let list = if section == Some(BroadcastSection::Past) {
                    self.broadcast_rows(&items, content_width, &mut index, disabled, cx, palette)
                } else {
                    self.broadcast_cards(
                        &items,
                        content_width,
                        &mut index,
                        disabled,
                        now,
                        cx,
                        palette,
                    )
                };
                v_flex()
                    .gap(space::M)
                    .child(widgets::heading(title, palette))
                    .child(list)
            }))
            .children(if searching {
                self.creator_pager(false, cx)
            } else if self.broadcasts.directory.filter == Filter::Mine {
                self.creator_pager(true, cx)
            } else {
                None
            })
            .into_any_element()
    }

    fn broadcast_card(
        &self,
        item: &BroadcastSummary,
        index: usize,
        (card_width, cover_height): (Pixels, Pixels),
        (disabled, now): (bool, f64),
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tour = item.tour_id.clone();
        let live_round = live_round(item);
        let live = item.ongoing;
        let alertable = item.section != BroadcastSection::Past && !disabled;
        let cover = self.cover(item, cx);
        v_flex()
            .id(("broadcast-card", index))
            .test_support()
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(item.tour_name.clone())
            .w(card_width)
            .flex_none()
            .rounded(radii::BOX)
            .overflow_hidden()
            .border_1()
            .border_color(palette.border)
            .bg(palette.elevated)
            .when(disabled, |card| {
                card.opacity(kchess_ui::theme::fade::DISABLED)
            })
            .when(!disabled, |card| {
                card.cursor_pointer()
                    .pressable_card(palette)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_listed(tour.clone(), live_round.clone(), window, cx)
                    }))
            })
            .child(
                div()
                    .h(cover_height)
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .rounded_t(radii::BOX - px(1.))
                    .bg(palette.accented)
                    .map(|area| match cover {
                        Some(cover) => area.child(
                            img(cover)
                                .size_full()
                                .rounded_t(radii::BOX - px(1.))
                                .object_fit(ObjectFit::Cover),
                        ),
                        None => area.child(
                            icon("radio")
                                .size(icon_size::HUGE)
                                .text_color(palette.text_muted),
                        ),
                    }),
            )
            .child(
                v_flex()
                    .gap(space::XS)
                    .p(space::M)
                    .child(
                        h_flex()
                            .justify_between()
                            .gap(space::S)
                            .text_size(font::SMALL)
                            .text_color(palette.text_muted)
                            .child(
                                div()
                                    .truncate()
                                    .child(item.round_name.clone().unwrap_or_default()),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .when(live, |time| {
                                        time.text_color(palette.error)
                                            .font_weight(FontWeight::MEDIUM)
                                    })
                                    .child(timing(item, now)),
                            )
                            .when(alertable, |row| {
                                row.child(self.alert_bell(
                                    ElementId::NamedInteger("broadcast-bell".into(), index as u64),
                                    &item.tour_id,
                                    cx,
                                ))
                            }),
                    )
                    .child(
                        div()
                            .text_label()
                            .line_clamp(2)
                            .child(item.tour_name.clone()),
                    )
                    .children(item.players.clone().map(|players| {
                        div()
                            .text_size(font::SMALL)
                            .text_color(palette.text_muted)
                            .line_clamp(2)
                            .child(players)
                    })),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn broadcast_cards(
        &self,
        items: &[BroadcastSummary],
        width: Pixels,
        index: &mut usize,
        disabled: bool,
        now: f64,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let (count, card_width) = widgets::columns(width, CARD_MIN, GRID_GAP);
        let cover_height = (card_width / 2.).floor();
        let mut cards = items
            .iter()
            .map(|item| {
                *index += 1;
                self.broadcast_card(
                    item,
                    *index,
                    (card_width, cover_height),
                    (disabled, now),
                    palette,
                    cx,
                )
            })
            .peekable();
        let mut rows = Vec::new();
        while cards.peek().is_some() {
            rows.push(
                h_flex()
                    .items_stretch()
                    .gap(GRID_GAP)
                    .children(cards.by_ref().take(count)),
            );
        }
        v_flex().gap(GRID_GAP).children(rows).into_any_element()
    }

    fn broadcast_rows(
        &self,
        items: &[BroadcastSummary],
        width: Pixels,
        index: &mut usize,
        disabled: bool,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let (count, row_width) = widgets::columns(width, ROW_MIN, ROW_GAP);
        let mut rows = items
            .iter()
            .map(|item| {
                *index += 1;
                let tour = item.tour_id.clone();
                let live_round = live_round(item);
                let cover = self.cover(item, cx);
                h_flex()
                    .id(("broadcast-row", *index))
                    .test_support()
                    .role(Role::Button)
                    .keyboard_focus(palette.primary)
                    .aria_label(item.tour_name.clone())
                    .w(row_width)
                    .flex_none()
                    .gap(space::M)
                    .p(space::S)
                    .rounded(radii::BOX)
                    .border_1()
                    .border_color(palette.border)
                    .bg(palette.elevated)
                    .when(disabled, |row| {
                        row.opacity(kchess_ui::theme::fade::DISABLED)
                    })
                    .when(!disabled, |row| {
                        row.cursor_pointer()
                            .pressable_card(palette)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_listed(tour.clone(), live_round.clone(), window, cx)
                            }))
                    })
                    .child(
                        div()
                            .flex_none()
                            .w(THUMB_WIDTH)
                            .h(THUMB_WIDTH / 2.)
                            .flex()
                            .items_center()
                            .justify_center()
                            .overflow_hidden()
                            .rounded(radii::SMALL)
                            .bg(palette.accented)
                            .map(|area| match cover {
                                Some(cover) => area.child(
                                    img(cover)
                                        .size_full()
                                        .rounded(radii::SMALL)
                                        .object_fit(ObjectFit::Cover),
                                ),
                                None => area.child(
                                    icon("radio")
                                        .size(icon_size::MEDIUM)
                                        .text_color(palette.text_muted),
                                ),
                            }),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(font::BODY)
                                    .font_weight(FontWeight::MEDIUM)
                                    .truncate()
                                    .child(item.tour_name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(font::SMALL)
                                    .text_color(palette.text_muted)
                                    .truncate()
                                    .child(
                                        item.players
                                            .clone()
                                            .or_else(|| item.round_name.clone())
                                            .unwrap_or_default(),
                                    ),
                            ),
                    )
                    .into_any_element()
            })
            .peekable();
        let mut lines = Vec::new();
        while rows.peek().is_some() {
            lines.push(h_flex().gap(ROW_GAP).children(rows.by_ref().take(count)));
        }
        v_flex().gap(ROW_GAP).children(lines).into_any_element()
    }

    fn cover(
        &self,
        item: &BroadcastSummary,
        cx: &mut Context<Self>,
    ) -> Option<std::sync::Arc<Image>> {
        let url = item.image.as_deref()?;
        crate::remote_image::handle(cx).read(cx).get(url)
    }
}
