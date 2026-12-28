use super::*;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;

impl WatchPage {
    fn notices(&self, cx: &mut Context<Self>, palette: &Palette) -> Vec<AnyElement> {
        let mut notices = Vec::new();
        if Self::playing_own_game(cx) {
            notices.push(
                widgets::StatusBanner::new(
                    widgets::Tone::Alert,
                    icon("swords"),
                    text::watch::YOU_ARE_IN_A_GAME.into(),
                )
                .detail(text::watch::WATCHING_IS_PAUSED_WHILE_YOUR_GAME.into())
                .into_any_element(),
            );
        }
        if self.tv_unreachable() {
            return notices;
        }
        let over = self.live.game.frame().is_some_and(|frame| frame.finished);
        let failed = match self.live.game.phase() {
            Some(WatchPhase::Error) => !matches!(
                self.failure,
                Some(ErrorKind::Refused | ErrorKind::NotFound | ErrorKind::Login)
            ),
            Some(WatchPhase::Ended) => !over,
            _ => false,
        };
        let retry = self.target.clone().filter(|_| failed).map(|target| {
            cx.listener(move |this, _: &ClickEvent, _, cx| this.watch(target.clone(), cx))
        });
        match (self.error.as_ref().map(text::said), retry) {
            (Some(error), Some(retry)) => notices.push(
                widgets::retry_line("watch-retry", error, palette.error, retry)
                    .id("watch-error")
                    .test_support()
                    .into_any_element(),
            ),
            (Some(error), None) => notices.push(
                div()
                    .id("watch-error")
                    .test_support()
                    .text_size(font::BODY)
                    .text_color(palette.error)
                    .child(error)
                    .into_any_element(),
            ),
            (None, Some(retry)) => notices.push(
                h_flex()
                    .child(widgets::try_again_inline("watch-retry").on_click(retry))
                    .into_any_element(),
            ),
            (None, None) => {}
        }
        notices.extend(
            self.reconnecting
                .as_ref()
                .map(|said| reconnecting_line("watch-reconnecting", said, palette)),
        );
        notices
    }
}

impl Render for WatchPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let selected = self.tab.index();
        let page = cx.entity().downgrade();
        let choose = move |index: usize, window: &mut Window, cx: &mut App| {
            let tab = Tab::ALL[index];
            page.update(cx, |page, cx| page.choose_tab(tab, window, cx))
                .ok();
        };
        let available = self.tab == Tab::Tv
            && self.live.game.frame().is_some_and(|frame| {
                !self.games.more.is_empty()
                    || frame
                        .previous
                        .as_ref()
                        .is_some_and(|games| !games.is_empty())
            });
        let expanded = available && self.games.expanded;
        let header = v_flex()
            .gap(space::M)
            .child(
                h_flex()
                    .justify_between()
                    .flex_wrap()
                    .gap(space::S)
                    .child(widgets::header_pills(
                        "watch-tabs",
                        Tab::pills(),
                        selected,
                        choose,
                        &palette,
                    ))
                    .when(available, |row| {
                        row.child(
                            Button::new("watch-more-toggle")
                                .ghost()
                                .small()
                                .aria_expanded(expanded)
                                .icon(icon(if expanded {
                                    "chevron-up"
                                } else {
                                    "chevron-down"
                                }))
                                .label(text::watch::MORE_GAMES)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.games.expanded = !this.games.expanded;
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .children(
                (self.tab == Tab::Broadcasts)
                    .then(|| self.broadcasts_toolbar(cx, &palette))
                    .flatten(),
            );
        let notices = self.notices(cx, &palette);
        let body = match self.tab {
            Tab::Tv if self.tv_unreachable() => self.tv_error(cx, &palette),
            Tab::Tv | Tab::Friends | Tab::Streamers | Tab::Simuls => {
                self.live_layout(window, cx, &palette)
            }
            Tab::Boards => self.boards_body(window, cx, &palette),
            Tab::Broadcasts => self.broadcasts_body(window, cx, &palette),
        };
        let more = (expanded || self.games.more_load.error().is_some())
            .then(|| self.more_games(cx, &palette))
            .flatten();
        let past = expanded
            .then(|| self.live.past_games(cx, &palette))
            .flatten();
        crate::game::surface::keys(div().id("watch-page"), &self.focus, cx)
            .on_key_down(cx.listener(Self::key))
            .size_full()
            .relative()
            .overflow_y_scroll()
            .track_scroll(self.players_in_view.scroll())
            .child(self.layout.probe(cx))
            .child(
                v_flex()
                    .gap(space::L)
                    .px(side_padding(window))
                    .pt(PAGE_TOP)
                    .pb(PAGE_BOTTOM)
                    .child(header)
                    .children(notices)
                    .children(more)
                    .children(past)
                    .child(body),
            )
    }
}

impl WatchPage {
    fn tv_unreachable(&self) -> bool {
        self.tab == Tab::Tv
            && self.channels.is_empty()
            && (self.error.is_some() || self.channels_error.is_some())
            && self.live.game.frame().is_none()
    }

    fn tv_error(&self, cx: &mut Context<Self>, palette: &Palette) -> AnyElement {
        let message = self
            .error
            .as_ref()
            .or(self.channels_error.as_ref())
            .map(text::said)
            .unwrap_or_default();
        widgets::card(palette)
            .child(
                widgets::empty_state(
                    icon("triangle-alert"),
                    message,
                    text::watch::LICHESS_TV_NEEDS_A_CONNECTION_TRY,
                    palette,
                )
                .child(h_flex().justify_center().mt(space::S).child(
                    crate::widgets::try_again("watch-try-again").on_click(cx.listener(
                        |this, _, window, cx| {
                            this.error = None;
                            this.channels_error = None;
                            this.load_channels(cx);
                            this.stop(cx);
                            this.resume(window, cx);
                        },
                    )),
                )),
            )
            .into_any_element()
    }
}

pub(crate) fn reconnecting_line(id: &'static str, said: &Said, palette: &Palette) -> AnyElement {
    widgets::hint(text::said(said), palette)
        .id(id)
        .test_support()
        .into_any_element()
}

pub(crate) fn live_badge(palette: &Palette) -> Div {
    widgets::badge(text::watch::LIVE, Look::Error, palette)
        .gap(space::XS)
        .child(icon("radio").size(icon_size::TINY))
}
