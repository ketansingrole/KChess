use super::*;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::font::TextRole as _;
use kchess_ui::theme::icon_size;

impl PlayersPage {
    fn known_names(&self, typed: &str, followed: &[String], cx: &Context<Self>) -> Vec<NameGroup> {
        let site = self.site;
        let clear = Button::new("players-recent-clear")
            .ghost()
            .small()
            .icon(icon("x"))
            // gpui-lints: allow(icon_per_label) empties the recent names; Clear elsewhere deletes
            .label(text::players::CLEAR)
            .accessibility_label(text::players::CLEAR_RECENT_PLAYERS)
            .on_click(cx.listener(move |_, _, _, cx| {
                player_search::clear_recent(site, cx);
                cx.notify();
            }));
        let recent = NameGroup {
            action: Some(clear.into_any_element()),
            ..NameGroup::new(
                text::players::RECENT.as_str(),
                "players-suggestion",
                player_search::recent(site, cx),
            )
        };
        match site {
            _ if self.fide_search => Vec::new(),
            GameSite::Lichess => vec![
                recent,
                NameGroup::new(
                    text::PAGE_FRIENDS.as_str(),
                    "players-followed",
                    followed.to_vec(),
                ),
            ],
            GameSite::Chesscom => {
                let starts = typed.trim().to_lowercase();
                let synced = kchess_ui_app::accounts::handle(cx)
                    .read(cx)
                    .chesscom()
                    .iter()
                    .map(|account| account.username.clone())
                    .collect();
                [
                    recent,
                    NameGroup::new(text::players::SYNCED.as_str(), "players-synced", synced),
                ]
                .into_iter()
                .map(|mut group| {
                    group
                        .names
                        .retain(|name| name.to_lowercase().starts_with(&starts));
                    group
                })
                .collect()
            }
        }
    }

    fn site_pills(&self, palette: &Palette, cx: &Context<Self>) -> impl IntoElement {
        let page = cx.entity().downgrade();
        let sites = super::chesscom::SITES;
        widgets::pills(
            "players-site",
            sites
                .iter()
                .map(|site| super::chesscom::site_label(*site))
                .chain(std::iter::once("FIDE"))
                .map(|label| widgets::Pill {
                    icon: None,
                    label: SharedString::new_static(label),
                    badge: None,
                    disabled: false,
                })
                .collect(),
            if self.fide_search {
                sites.len()
            } else {
                sites
                    .iter()
                    .position(|chosen| *chosen == self.site)
                    .unwrap_or_default()
            },
            move |index, window, cx| {
                page.update(cx, |page, cx| match sites.get(index) {
                    Some(&site) => {
                        page.choose_fide(false, window, cx);
                        page.choose_site(site, window, cx);
                    }
                    None => page.choose_fide(true, window, cx),
                })
                .ok();
            },
            true,
            palette,
        )
    }

    pub(super) fn search(
        &self,
        followed: &[String],
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Div {
        let online = kchess_ui_app::network::online(cx);
        let fide = self.fide_search;
        let field_name = self.field_name();
        let busy = self.profile_loading.busy() || self.fide_loading.busy();
        let shown = if fide {
            self.fide.as_ref().map(|player| player.name.clone())
        } else {
            self.shown_name()
        };
        let typed = self.input.read(cx).value().to_string();
        let known = self.known_names(&typed, followed, cx);
        let field = widgets::search_input(&self.input, field_name)
            .disabled(!online)
            .when(busy, |field| {
                field.suffix(widgets::spinner(widgets::SpinnerSize::BesideText))
            })
            .into_any_element();
        let search = player_search::name_search(
            player_search::NameSearch {
                id: "players-match",
                field,
                typed: &typed,
                typed_hint: (!fide).then_some(text::players::LOOK_UP.as_str()),
                known,
                shown: shown.as_deref(),
            },
            &self.names,
            |page: &mut Self| &mut page.names,
            |page, pick, window, cx| page.pick(pick, window, cx),
            palette,
            cx,
        );
        let site_pills = self.site_pills(palette, cx);
        v_flex()
            .w_full()
            .gap(space::S)
            .child(h_flex().justify_center().child(site_pills))
            .child(player_search::centred_search(search))
            .children(
                self.profile_loading
                    .error()
                    .or(self.fide_loading.error())
                    .map(|error| {
                        h_flex()
                            .justify_center()
                            .id("players-error")
                            .test_support()
                            .aria_label(error.clone())
                            .gap(space::S_NUDGE)
                            .text_size(font::BODY)
                            .text_color(palette.error)
                            .child(icon("circle-alert").size(icon_size::SMALL))
                            .child(error)
                    }),
            )
    }

    fn profile_actions(&self, username: &str, cx: &Context<Self>) -> Div {
        let accounts = kchess_ui_app::accounts::handle(cx).read(cx);
        let me = accounts.active(cx);
        let connected = !accounts.connected().is_empty();
        let followed = accounts
            .all()
            .iter()
            .any(|account| account.username.eq_ignore_ascii_case(username));
        let busy = accounts.busy;
        let kid = accounts.kid_mode(cx);
        let not_me = me
            .as_deref()
            .is_none_or(|me| !me.eq_ignore_ascii_case(username));
        let playing = self.status.as_ref().is_some_and(|status| status.playing);
        let (follow_name, challenge_name, watched) = (
            username.to_string(),
            username.to_string(),
            username.to_string(),
        );
        h_flex()
            .flex_wrap()
            .gap(space::S)
            .when(!followed, |row| {
                row.child(
                    Button::new("players-follow")
                        .small()
                        .outline()
                        .icon(icon("user-plus"))
                        .label(text::players::FOLLOW_PLAYER)
                        .disabled(busy)
                        .on_click(move |_, window, cx| follow(follow_name.clone(), window, cx)),
                )
            })
            .when(connected && not_me, |row| {
                row.child(
                    Button::new("players-challenge")
                        .small()
                        .primary()
                        .icon(icon("swords"))
                        .label(text::players::CHALLENGE)
                        .on_click(move |_, window, cx| {
                            follow_link(Link::ChallengePlayer(challenge_name.clone()), window, cx)
                        }),
                )
                .when(!kid, |row| {
                    row.child(
                        Button::new("players-message")
                            .small()
                            .outline()
                            .icon(icon("message-circle"))
                            .label(text::players::MESSAGE)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.open_message(window, cx)),
                            ),
                    )
                })
            })
            .when(playing, |row| {
                row.child(
                    Button::new("players-watch")
                        .small()
                        .outline()
                        .icon(icon("tv"))
                        .label(text::PAGE_WATCH)
                        .on_click(move |_, window, cx| {
                            follow_link(Link::WatchPlayer(watched.clone()), window, cx)
                        }),
                )
            })
            .children(self.relation.as_ref().map(|relation| {
                let label = if relation.blocking {
                    text::players::UNBLOCK
                } else {
                    text::players::BLOCK
                };
                let page = cx.entity().downgrade();
                Button::new("players-more")
                    .small()
                    .size(kchess_ui::widgets::ICON_TARGET)
                    .ghost()
                    .icon(icon("ellipsis"))
                    .tooltip(text::players::MORE_ACTIONS)
                    .accessibility_label(text::players::MORE_ACTIONS)
                    .disabled(!kchess_ui_app::network::online(cx))
                    .dropdown_menu(move |menu, _, _| {
                        let page = page.clone();
                        menu.item(PopupMenuItem::new(label).icon(icon("ban")).on_click(
                            move |_, window, cx| {
                                page.update(cx, |page, cx| page.toggle_block(window, cx))
                                    .ok();
                            },
                        ))
                    })
            }))
    }

    pub(super) fn score_line(&self, me: Option<&str>, username: &str) -> Option<String> {
        self.record.as_ref().zip(me).and_then(|(record, me)| {
            let games = Some(record.nb_games).filter(|games| *games > 0)?;
            let of = |users: &std::collections::BTreeMap<String, f64>, name: &str| {
                users.get(&name.to_lowercase()).copied().unwrap_or_default()
            };
            let mut text = text::players::you_over_games(
                me,
                &(of(&record.users, me)),
                &(of(&record.users, username)),
                username,
                games,
            );
            if let Some(matchup) = record.matchup.as_ref().filter(|today| today.nb_games > 0) {
                text.push_str(&text::players::today(
                    &(of(&matchup.users, me)),
                    &(of(&matchup.users, username)),
                ));
            }
            Some(text)
        })
    }

    pub(super) fn profile_card(
        &self,
        profile: &LichessUser,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Div {
        let username = profile.username.clone();
        let accounts = kchess_ui_app::accounts::handle(cx).read(cx);
        let me = accounts.active(cx);
        let status = self.status.clone().unwrap_or_default();
        let title = profile.title.as_deref();
        let games = profile
            .count
            .as_ref()
            .and_then(|count| count.all)
            .unwrap_or_default();
        let mut line = text::games_count(text::Count::of(games as f64));
        line.push_str(&text::players::joined(
            profile
                .created_at
                .map_or("?".into(), |at| local_date(at as f64)),
        ));
        if let Some(seen) = profile.seen_at {
            line.push_str(&text::players::seen(local_date(seen as f64)));
        }
        let score = self.score_line(me.as_deref(), &username);
        widgets::card(palette)
            .gap(space::M)
            .child(
                h_flex()
                    .justify_between()
                    .items_start()
                    .flex_wrap()
                    .gap(space::S)
                    .child(player_heading(
                        title,
                        username.clone(),
                        status.online.then_some(if status.playing {
                            text::players::PLAYING.as_str()
                        } else {
                            text::players::ONLINE.as_str()
                        }),
                        line,
                        palette,
                    ))
                    .child(self.profile_actions(&username, cx)),
            )
            .when(
                self.relation
                    .as_ref()
                    .is_some_and(|relation| relation.blocking),
                |card| {
                    card.child(widgets::hint(
                        text::players::blocked_by(me.clone().unwrap_or_default()),
                        palette,
                    ))
                },
            )
            .when(!self.extras_failed.is_empty(), |card| {
                card.child(widgets::hint(
                    text::players::could_not_load(
                        self.extras_failed
                            .iter()
                            .map(|failed| failed.to_string())
                            .collect::<Vec<_>>()
                            .join(text::players::OR.as_str()),
                    ),
                    palette,
                ))
            })
            .children(
                profile
                    .profile
                    .as_ref()
                    .and_then(|profile| profile.bio.clone())
                    .map(|bio| div().text_size(font::BODY).child(bio)),
            )
            .children(score.map(|score| {
                h_flex()
                    .gap(space::S)
                    .px(space::M)
                    .py(space::S)
                    .rounded(radii::BOX)
                    .bg(palette.elevated)
                    .text_size(font::BODY)
                    .child(icon("scale").size(icon_size::MEDIUM))
                    .child(score)
            }))
            .child(self.history.clone())
    }

    pub(super) fn record_frame(
        &self,
        rating: Option<(String, Vec<String>)>,
        palette: &Palette,
    ) -> Div {
        widgets::card(palette).gap(space::S).child(
            h_flex()
                .justify_between()
                .items_start()
                .gap(space::S)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(widgets::heading(text::players::RECORD, palette))
                        .children(rating.map(|(rating, parts)| {
                            h_flex()
                                .flex_wrap()
                                .gap(space::S)
                                .items_baseline()
                                .text_size(font::SMALL)
                                .text_color(palette.text_muted)
                                .child(
                                    div()
                                        .id("players-rating")
                                        .test_support()
                                        .aria_label(rating.clone())
                                        .text_title()
                                        .text_color(palette.highlighted)
                                        .child(rating),
                                )
                                .child(parts.join(" · "))
                        })),
                )
                .child(
                    div().w(px(150.)).flex_none().child(
                        Select::new(&self.perf_select)
                            .small()
                            .accessibility_label(text::players::RATING_SPEED),
                    ),
                ),
        )
    }

    pub(super) fn record_card(&self, palette: &Palette, cx: &mut Context<Self>) -> Div {
        let rating = self.stats.as_ref().map(|stats| {
            let mut parts = Vec::new();
            if let Some(deviation) = stats.deviation {
                parts.push(format!("± {}", deviation.round()));
            }
            if let Some(rank) = stats.rank {
                parts.push(text::players::rank(rank));
            }
            if let Some(percentile) = stats.percentile {
                parts.push(text::players::better_than_of_players(&percentile));
            }
            (
                stats.rating.map_or("–".into(), |r| r.round().to_string()),
                parts,
            )
        });
        let mut card = self.record_frame(rating, palette);
        if let Some(error) = self.stats_loading.error() {
            return card.child(widgets::retry_line(
                "players-stats-retry",
                error.clone(),
                palette.error,
                cx.listener(|this, _, _, cx| this.load_stats(cx)),
            ));
        }
        let Some(stats) = &self.stats else {
            return card.child(widgets::loading_rows(
                "players-stats-loading",
                text::players::LOADING,
                3,
                palette,
            ));
        };
        let counts = stats.count.clone().unwrap_or_default();
        let count = |value: Option<i64>| value.unwrap_or_default() as f64;
        let rows = record_rows(stats);
        card = card
            .child(widgets::result_row(
                text::players::RESULTS,
                None,
                (count(counts.win), count(counts.draw), count(counts.loss)),
                palette,
            ))
            .child(detail_rows(rows, palette));
        card.child(
            h_flex()
                .flex_wrap()
                .items_start()
                .gap(space::L)
                .mt(space::S)
                .child(opponent_list(
                    text::players::BEST_RATED_WINS.as_str(),
                    &stats.best_wins,
                    text::players::NONE_YET.as_str(),
                    "best-win",
                    palette,
                ))
                .child(opponent_list(
                    text::players::WORST_RATED_LOSSES.as_str(),
                    &stats.worst_losses,
                    text::players::NONE.as_str(),
                    "worst-loss",
                    palette,
                )),
        )
    }

    fn board_head(&self, palette: &Palette) -> Div {
        h_flex()
            .flex_wrap()
            .gap(space::S)
            .justify_between()
            .items_center()
            .child(widgets::heading(text::players::LEADERBOARD, palette))
            .child(
                h_flex()
                    .gap(space::S)
                    .child(
                        div().w(px(144.)).child(
                            Select::new(&self.title_select)
                                .small()
                                .disabled(self.board.is_none())
                                .accessibility_label(text::players::LEADERBOARD_TITLES),
                        ),
                    )
                    .child(
                        div().w(px(160.)).child(
                            Select::new(&self.board_select)
                                .small()
                                .accessibility_label(text::players::LEADERBOARD_SPEED),
                        ),
                    ),
            )
    }

    pub(super) fn board_card(&self, palette: &Palette, cx: &mut Context<Self>) -> Div {
        let card = widgets::card(palette)
            .gap(space::S)
            .child(self.board_head(palette));
        if let Some(error) = self.board_loading.error() {
            return card.child(widgets::retry_line(
                "players-board-retry",
                error.clone(),
                palette.error,
                cx.listener(|this, _, _, cx| this.load_board(cx)),
            ));
        }
        if self.board_perf == LeaderboardCategory::Top {
            return card.child(self.tops_grid(palette, cx));
        }
        let Some(board) = &self.board else {
            return card.child(widgets::loading_rows(
                "players-board-loading",
                text::players::LOADING,
                5,
                palette,
            ));
        };
        let filter = self.board_title;
        let shown: Vec<(usize, &LeaderboardEntry)> = board
            .iter()
            .enumerate()
            .filter(|(_, entry)| title_shown(filter, entry.title.as_deref()))
            .collect();
        if shown.is_empty() && !board.is_empty() {
            let none = match filter {
                LeaderboardTitles::Titled => {
                    text::players::NO_TITLED_PLAYERS_IN_THIS_LEADERBOARD.to_string()
                }
                title => text::players::no_in_this_leaderboard_2(title.as_str()),
            };
            return card.child(
                h_flex()
                    .gap(space::S)
                    .items_center()
                    .child(widgets::hint(none, palette))
                    .child(
                        widgets::text_button("players-board-all")
                            .label(text::players::SHOW_ALL_PLAYERS)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_titles(LeaderboardTitles::All, cx)
                            })),
                    ),
            );
        }
        card.child(
            widgets::nested_scroll(
                v_flex().id("players-board").max_h(px(512.)),
                &self.list_scroll,
            )
            .text_size(font::BODY)
            .children(
                shown
                    .into_iter()
                    .map(|(index, entry)| board_row(index, entry, palette)),
            ),
        )
    }

    fn tops_grid(&self, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(tops) = &self.tops else {
            return widgets::loading_rows(
                "players-tops-loading",
                text::players::LOADING,
                5,
                palette,
            )
            .into_any_element();
        };
        h_flex()
            .id("players-tops")
            .test_support()
            .flex_wrap()
            .items_start()
            .gap(space::L)
            .text_size(font::BODY)
            .children(tops.iter().enumerate().map(|(list, top)| {
                let key = top.perf.as_str();
                let perf = Perf::from_key(key);
                let label = kchess_domain::records::ratings::perf_label(key)
                    .unwrap_or(key)
                    .to_string();
                v_flex()
                    .w(px(220.))
                    .gap(space::XXS)
                    .child(
                        widgets::text_button(("players-tops-category", list))
                            .label(label)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if let Some(perf) = perf {
                                    this.show_category(perf, window, cx)
                                }
                            })),
                    )
                    .children(top.players.iter().enumerate().map(|(index, entry)| {
                        h_flex()
                            .id(("players-tops-row", list * 10 + index))
                            .test_support()
                            .aria_label(SharedString::from(format!(
                                "{}. {}, {}",
                                index + 1,
                                entry.username,
                                entry.rating.round()
                            )))
                            .gap(space::S)
                            .child(
                                div()
                                    .w(px(20.))
                                    .flex_none()
                                    .text_align_end()
                                    .text_color(palette.text_muted)
                                    .child((index + 1).to_string()),
                            )
                            .children(entry.title.clone().map(|title| {
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(palette.warning)
                                    .child(title)
                            }))
                            .child(div().flex_1().min_w_0().child(player_link(
                                ("players-tops-name", list * 10 + index),
                                entry.username.clone(),
                                palette.primary,
                            )))
                            .child(
                                div()
                                    .font_features(widgets::tabular())
                                    .child(entry.rating.round().to_string()),
                            )
                    }))
            }))
            .into_any_element()
    }

    pub(super) fn days_card(&self, narrow: bool, palette: &Palette) -> Div {
        let card = widgets::card(palette)
            .gap(space::S)
            .child(widgets::heading(text::ACTIVITY, palette));
        if self.days_error {
            return card.child(widgets::hint(
                text::players::LICHESS_ISNT_SENDING_THIS_PLAYERS_ACTIVITY,
                palette,
            ));
        }
        match &self.days {
            None => card.child(widgets::loading_rows(
                "players-days-loading",
                text::players::LOADING,
                3,
                palette,
            )),
            Some(days) if days.is_empty() => {
                card.child(widgets::hint(text::players::NO_RECENT_ACTIVITY, palette))
            }
            Some(days) => card.child(kchess_ui_data::activity::activity_list(
                "players-activity",
                &kchess_ui_data::activity::activity_groups(days),
                narrow,
                palette,
            )),
        }
    }

    pub(super) fn games_card(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let card = widgets::card(palette)
            .gap(space::S)
            .child(widgets::heading(text::RECENT_GAMES, palette));
        if self.games_error {
            return card.child(widgets::retry_line(
                "players-games-retry",
                text::players::LICHESS_ISNT_SENDING_THIS_PLAYERS_GAMES,
                palette.text_muted,
                cx.listener(|this, _, _, cx| this.load_activity(cx)),
            ));
        }
        match &self.games {
            None => card.child(widgets::loading_rows(
                "players-games-loading",
                text::players::LOADING,
                4,
                palette,
            )),
            Some(games) if games.is_empty() => {
                card.child(widgets::hint(text::NO_GAMES_YET, palette))
            }
            Some(games) => card.children(games.iter().enumerate().map(|(index, game)| {
                let chosen = game.clone();
                game_row(
                    ("players-game", index),
                    game,
                    None,
                    RowDetail::NoReview,
                    move |window, cx| {
                        kchess_ui_board::analysis::open_lichess_game(chosen.clone(), window, cx)
                    },
                    palette,
                )
            })),
        }
    }
}

pub(super) fn player_heading(
    title: Option<&str>,
    username: String,
    status: Option<&'static str>,
    line: String,
    palette: &Palette,
) -> Div {
    v_flex()
        .gap(space::XXS)
        .child(
            h_flex()
                .gap(space::S)
                .text_title()
                .children(
                    title.map(|title| widgets::badge(title.to_string(), Look::Primary, palette)),
                )
                .child(username)
                .children(status.map(|status| widgets::badge(status, Look::Success, palette))),
        )
        .child(widgets::hint(line, palette))
}
fn record_rows(stats: &PerfStats) -> [(text::Message, String); 8] {
    let counts = stats.count.clone().unwrap_or_default();
    let count = |value: Option<i64>| value.unwrap_or_default() as f64;
    let mark = |mark: &Option<kchess_contracts::types::PerfMark>| match mark {
        Some(mark) => format!(
            "{} · {}",
            mark.rating,
            kchess_ui::dates::written_date(&mark.at)
                .map(|at| kchess_ui::dates::date_format(at, kchess_ui::locale::Form::Date))
                .unwrap_or_default()
        ),
        None => "–".into(),
    };
    let streak = |streak: kchess_contracts::types::PerfStreak, word: &str| {
        text::players::now(streak.current, word, streak.best)
    };
    [
        (
            text::GAMES,
            text::players::rated(&count(counts.all), &count(counts.rated)),
        ),
        (
            text::players::OPPONENTS_AVERAGE,
            counts.op_avg.unwrap_or_default().round().to_string(),
        ),
        (text::players::TIME_PLAYED, hours(count(counts.seconds))),
        (
            text::players::TOURNAMENT_GAMES,
            text::players::berserked(&count(counts.tour), &count(counts.berserk)),
        ),
        (text::players::HIGHEST, mark(&stats.highest)),
        (text::players::LOWEST, mark(&stats.lowest)),
        (
            text::players::WINNING_STREAK,
            streak(stats.win_streak, "best"),
        ),
        (
            text::players::LOSING_STREAK,
            streak(stats.loss_streak, "worst"),
        ),
    ]
}

fn opponent_list(
    title: &'static str,
    list: &[PerfResult],
    none: &'static str,
    id: &'static str,
    palette: &Palette,
) -> Div {
    let entries = list.to_vec();
    v_flex()
        .flex_1()
        .min_w(px(160.))
        .gap(space::XS)
        .text_size(font::BODY)
        .child(div().font_weight(FontWeight::MEDIUM).child(title))
        .when(entries.is_empty(), |list| {
            list.child(div().text_color(palette.text_muted).child(none))
        })
        .children(entries.into_iter().enumerate().map(move |(index, entry)| {
            let name = entry.opponent.clone();
            h_flex()
                .justify_between()
                .gap(space::M)
                .child(player_link((id, index), name, palette.primary))
                .child(
                    div()
                        .text_color(palette.text_muted)
                        .child(entry.opponent_rating.to_string()),
                )
        }))
}

fn numeric(width: f32) -> Div {
    div()
        .w(px(width))
        .flex_none()
        .text_align_end()
        .font_features(widgets::tabular())
}

fn board_row(index: usize, entry: &LeaderboardEntry, palette: &Palette) -> AnyElement {
    let name = entry.username.clone();
    let progress = entry.progress;
    h_flex()
        .id(("players-board-row", index))
        .test_support()
        .gap(space::M)
        .py(space::XS)
        .border_t_1()
        .border_color(palette.border)
        .child(
            numeric(28.)
                .text_color(palette.text_muted)
                .child((index + 1).to_string()),
        )
        .child(
            div()
                .id(("players-board-title", index))
                .test_support()
                .w(px(32.))
                .flex_none()
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.warning)
                .children(entry.title.clone()),
        )
        .child(
            div()
                .id(("players-board-player", index))
                .test_support()
                .flex_1()
                .min_w_0()
                .child(player_link(
                    ("players-board-name", index),
                    name,
                    palette.primary,
                )),
        )
        .child(numeric(48.).child(entry.rating.round().to_string()))
        .child(
            numeric(40.)
                .id(("players-board-change", index))
                .tooltip(|window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(
                        text::players::RATING_CHANGE_OVER_THE_LAST_12.text(),
                    )
                    .build(window, cx)
                })
                .text_size(font::SMALL)
                .text_color(if progress > 0. {
                    palette.success
                } else if progress < 0. {
                    palette.error
                } else {
                    palette.text_muted
                })
                .child(match progress {
                    p if p > 0. => format!("+{p}"),
                    p if p < 0. => p.to_string(),
                    _ => String::new(),
                }),
        )
        .into_any_element()
}

pub(super) fn detail_rows(
    rows: impl IntoIterator<Item = (text::Message, String)>,
    palette: &Palette,
) -> Div {
    v_flex().children(rows.into_iter().map(|(label, value)| {
        h_flex()
            .justify_between()
            .gap(space::L)
            .py(space::S)
            .border_t_1()
            .border_color(palette.border)
            .text_size(font::BODY)
            .child(div().text_color(palette.text_muted).child(label))
            .child(value)
    }))
}
