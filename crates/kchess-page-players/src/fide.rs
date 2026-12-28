use super::*;
use kchess_contracts::check::FideId;
use kchess_contracts::types::{FidePlayer, FideRatingHistory, FideRatingPoint, RatingSeries};
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font::TextRole as _;

pub(super) fn fide_series(history: &FideRatingHistory) -> Vec<RatingSeries> {
    let series = |name: &str, points: &[FideRatingPoint]| RatingSeries {
        name: name.into(),
        points: points
            .iter()
            .map(|point| {
                [
                    i64::from(point.year),
                    i64::from(point.month) - 1,
                    1,
                    i64::from(point.rating),
                ]
            })
            .collect(),
    };
    vec![
        series(text::players::STANDARD.as_str(), &history.standard),
        series(text::SPEED_RAPID.as_str(), &history.rapid),
        series(text::SPEED_BLITZ.as_str(), &history.blitz),
    ]
}

impl PlayersPage {
    pub(super) fn field_name(&self) -> &'static str {
        if self.fide_search {
            text::players::FIDE_PLAYER.as_str()
        } else {
            super::chesscom::field_label(self.site)
        }
    }

    pub(crate) fn choose_fide(&mut self, fide: bool, window: &mut Window, cx: &mut Context<Self>) {
        if fide != self.fide_search {
            kchess_ui_app::prefs::set(cx, ViewPreference::PlayersFide(Some(fide)));
        }
        self.set_site(fide, window, cx);
    }

    pub(super) fn set_site(&mut self, fide: bool, window: &mut Window, cx: &mut Context<Self>) {
        if fide == self.fide_search {
            return;
        }
        self.redo = None;
        self.fide_search = fide;
        self.chesscom = None;
        self.names.clear();
        self.profile_loading.clear_error();
        self.fide_loading.clear_error();
        let placeholder = self.field_name();
        self.input.update(cx, |input, cx| {
            input.set_value("", window, cx);
            input.set_placeholder(placeholder, window, cx);
        });
        cx.notify();
    }

    pub(super) fn search_fide(&mut self, cx: &mut Context<Self>) {
        let typed = self.input.read(cx).value().to_string();
        self.names
            .search_fide(&typed, |page: &mut Self| &mut page.names, cx);
    }

    pub(super) fn enter_fide(
        &mut self,
        entered: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let first = self.names.found().first().map(|found| found.pick.clone());
        let id = entered
            .and_then(|pick| pick.parse::<u64>().ok())
            .or_else(|| first.and_then(|pick| pick.parse().ok()));
        if let Some(id) = id {
            self.show_fide(id, window, cx);
        }
    }

    pub(super) fn pick(&mut self, pick: String, window: &mut Window, cx: &mut Context<Self>) {
        if !self.fide_search {
            self.pick_name(pick, window, cx);
        } else if let Ok(id) = pick.parse() {
            self.show_fide(id, window, cx);
        }
    }

    pub(crate) fn show_fide(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.set_site(true, window, cx);
        let shown = self.fide.as_ref().map(|player| player.id);
        if !self.fide_loading.busy() && shown == Some(id) {
            return;
        }
        self.redo = None;
        self.profile_loading.stop();
        self.profile = None;
        self.names.clear();
        self.fide_asked = Some(id);
        self.looked_up = self.input.read(cx).value().trim().to_string();
        let turn = self.fide_loading.start();
        cx.notify();
        let player = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::FidePlayer {
                id: FideId::new(id)?,
            })
        }));
        let task = cx.spawn_in(window, async move |this, cx| {
            let found = player.await;
            this.update_in(cx, |this, window, cx| {
                if !this.fide_loading.settle(turn, "players", &found) {
                    return;
                }
                match found {
                    Ok(found) => this.fide_found(found, window, cx),
                    Err(_) => this.fide = None,
                }
                cx.notify();
            })
            .ok();
        });
        self.fide_loading.hold(task);
    }

    fn fide_found(&mut self, player: FidePlayer, window: &mut Window, cx: &mut Context<Self>) {
        let (id, name) = (player.id, player.name.clone());
        if self.asks_for_the_same_name(cx) {
            self.input
                .update(cx, |input, cx| input.set_value(name, window, cx));
        }
        self.fide = Some(player);
        self.load_fide_history(id, cx);
    }

    fn load_fide_history(&mut self, id: u64, cx: &mut Context<Self>) {
        let turn = self.fide_loading.current();
        self.fide_history
            .update(cx, |history, cx| history.clear(cx));
        let ratings = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::FideRatings {
                id: FideId::new(id)?,
            })
        }));
        let page = cx.entity().downgrade();
        let task = cx.spawn(async move |this, cx| {
            let answer = ratings.await;
            this.update(cx, |this, cx| {
                if !this.fide_loading.is_current(turn) {
                    return;
                }
                let (series, withheld) = match answer {
                    Ok(history) => (fide_series(&history), None),
                    Err(cause) => {
                        kchess_ui_app::loading::failure("players", &cause);
                        let retry: Retry = Rc::new(move |_, cx| {
                            page.update(cx, |page, cx| page.load_fide_history(id, cx))
                                .ok();
                        });
                        let text = SharedString::new_static(
                            text::players::LICHESS_ISNT_SENDING_THIS_PLAYERS_FIDE.as_str(),
                        );
                        (Vec::new(), Some((text, retry)))
                    }
                };
                this.fide_history.update(cx, |history, cx| {
                    history.set(series, Vec::new(), cx);
                    history.set_withheld(withheld, cx);
                });
            })
            .ok();
        });
        self.fide_loading.hold(task);
    }

    pub(super) fn fide_card(
        &self,
        player: &FidePlayer,
        palette: &Palette,
    ) -> impl IntoElement + use<> {
        let mut line = Vec::new();
        if !player.federation.is_empty() {
            line.push(player.federation.clone());
        }
        if let Some(year) = player.year {
            line.push(text::players::born(year));
        }
        line.push(text::players::fide_id(player.id));
        let ratings = [
            ("standard", text::players::STANDARD, player.standard),
            ("rapid", text::SPEED_RAPID, player.rapid),
            ("blitz", text::SPEED_BLITZ, player.blitz),
        ];
        widgets::card(palette)
            .id("players-fide-card")
            .test_support()
            .gap(space::M)
            .child(
                v_flex()
                    .gap(space::XXS)
                    .child(
                        h_flex()
                            .gap(space::S)
                            .text_title()
                            .children(
                                player
                                    .title
                                    .clone()
                                    .map(|title| widgets::badge(title, Look::Primary, palette)),
                            )
                            .child(player.name.clone())
                            .when(player.inactive, |row| {
                                row.child(widgets::badge(
                                    text::players::INACTIVE,
                                    Look::NeutralSoft,
                                    palette,
                                ))
                            }),
                    )
                    .child(widgets::hint(line.join(" · "), palette)),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(space::XXL)
                    .children(ratings.into_iter().map(|(key, label, rating)| {
                        v_flex()
                            .id(SharedString::from(format!("players-fide-{key}")))
                            .test_support()
                            .aria_label(match rating {
                                Some(rating) => text::players::rated_as(label, rating),
                                None => text::players::unrated(label),
                            })
                            .child(widgets::caption(label, palette))
                            .child(
                                div()
                                    .text_title()
                                    .font_features(widgets::tabular())
                                    .child(rating.map_or("–".to_string(), |r| r.to_string())),
                            )
                    })),
            )
            .child(self.fide_history.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::fide_series;
    use kchess_contracts::types::FideRatingHistory;
    use kchess_contracts::types::FideRatingPoint;

    #[test]
    fn fide_months_are_drawn_from_their_first_day() {
        let history = FideRatingHistory {
            standard: vec![FideRatingPoint {
                year: 2026,
                month: 1,
                rating: 2746,
            }],
            ..FideRatingHistory::default()
        };
        let series = fide_series(&history);
        assert_eq!(series[0].name, "Standard");
        assert_eq!(series[0].points, [[2026, 0, 1, 2746]]);
        assert!(series[1].points.is_empty() && series[2].points.is_empty());
    }
}
