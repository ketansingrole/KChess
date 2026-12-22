use super::*;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::font::TextRole as _;

pub(crate) fn connection_lost(window: &mut Window, cx: &mut App) {
    if kchess_ui_nav::shell::current_page(cx) != Some(kchess_ui_nav::page::Page::Online) {
        return;
    }
    let handle = crate::state::handle(cx);
    if handle.read(cx).phase() != Phase::Disconnected
        || !handle.update(cx, |online, _| online.mark_alerted())
    {
        return;
    }
    let online = handle.read(cx);
    let failure = connection_failure(online);
    let status = online
        .game()
        .status
        .as_ref()
        .map(text::said)
        .unwrap_or_default();
    let id = online.id().to_string();
    let ok = match failure {
        Failure::Login => text::online::ACCOUNT_SETTINGS,
        Failure::Refused => text::PAGE_WATCH,
        Failure::Interrupted | Failure::Checking | Failure::Elsewhere => text::online::RECONNECT,
    };
    crate::widgets::ask(
        window,
        cx,
        crate::widgets::Question {
            title: failure.title().into(),
            description: status.into(),
            ok: ok.into(),
            variant: gpui_kit::component::button::ButtonVariant::Primary,
            cancel: text::online::CLOSE.into(),
        },
        move |window, cx| match failure {
            Failure::Login => kchess_ui_nav::shell::open_settings(
                kchess_ui_nav::sections::Section::Accounts,
                window,
                cx,
            ),
            Failure::Refused => {
                crate::state::handle(cx).update(cx, |online, cx| online.stop(cx));
                follow(Link::WatchGame(id.clone()), window, cx)
            }
            _ => crate::state::handle(cx).update(cx, |online, cx| online.reconnect(cx)),
        },
        |_, _| {},
    );
}

fn lichess_signal_from_latency(ms: f64) -> usize {
    match ms {
        ms if ms < 150. => 4,
        ms if ms < 300. => 3,
        ms if ms < 500. => 2,
        _ => 1,
    }
}

const QUALITY: [kchess_ui::text::Message; 5] = [
    kchess_ui::text::Message::verbatim(""),
    text::online::POOR,
    text::online::FAIR,
    text::online::GOOD,
    text::online::GREAT,
];

fn ping_stats(samples: &[f64]) -> Option<(f64, f64, f64)> {
    let current = *samples.last()?;
    let average = (samples.iter().sum::<f64>() / samples.len() as f64).round();
    let worst = samples.iter().copied().fold(f64::MIN, f64::max);
    Some((current, average, worst))
}

const PING_GRAPH_FLOOR_MS: f64 = 200.;

fn ping_points(samples: &[f64]) -> Vec<(f32, f32)> {
    if samples.len() < 2 {
        return Vec::new();
    }
    let ceiling = samples.iter().copied().fold(PING_GRAPH_FLOOR_MS, f64::max);
    samples
        .iter()
        .enumerate()
        .map(|(index, ms)| {
            let x = index as f32 / (samples.len() - 1) as f32;
            let y = 1. - (ms.min(ceiling) / ceiling) as f32;
            (x, y)
        })
        .collect()
}

fn connection_row(label: &'static str, value: String, palette: &Palette) -> Div {
    h_flex()
        .justify_between()
        .gap(space::L)
        .child(div().text_color(palette.text_muted).child(label))
        .child(div().font_weight(FontWeight::MEDIUM).child(value))
}

fn own_connection_panel(cx: &App, palette: &Palette) -> Stateful<Div> {
    let online = crate::state::handle(cx).read(cx);
    let stats = ping_stats(&online.latency);
    let points = ping_points(&online.latency);
    let downloaded = crate::accounts::handle(cx)
        .read(cx)
        .downloaded(online.account());
    let line = palette.primary;
    v_flex()
        .id("own-connection-panel")
        .w(px(240.))
        .gap(space::S)
        .text_size(font::SMALL)
        .aria_label(text::online::YOUR_CONNECTION)
        .child(
            h_flex()
                .justify_between()
                .child(match stats {
                    Some((current, _, _)) => h_flex()
                        .items_baseline()
                        .gap(space::XXS)
                        .child(div().text_heading().child(format!("{}", current.round())))
                        .child(
                            div()
                                .text_color(palette.text_muted)
                                .child(text::online::MS_PING),
                        ),
                    None => h_flex()
                        .text_color(palette.text_muted)
                        .child(text::online::MEASURING_PING),
                })
                .children(stats.map(|(current, _, _)| {
                    div()
                        .text_color(palette.success)
                        .child(QUALITY[lichess_signal_from_latency(current)])
                })),
        )
        .when(!points.is_empty(), |panel| {
            panel.child(
                div()
                    .id("ping-graph")
                    .role(Role::Image)
                    .aria_label(text::online::RECENT_PING)
                    .w_full()
                    .h(px(36.))
                    .child(
                        canvas(
                            |_, _, _| {},
                            move |bounds, (), window, _| {
                                let (width, height) =
                                    (bounds.size.width.as_f32(), bounds.size.height.as_f32());
                                let at = |(x, y): (f32, f32)| {
                                    point(
                                        bounds.origin.x + px(x * width),
                                        bounds.origin.y + px(1. + y * (height - 2.)),
                                    )
                                };
                                let mut path = PathBuilder::stroke(px(1.5));
                                path.move_to(at(points[0]));
                                for point in &points[1..] {
                                    path.line_to(at(*point));
                                }
                                if let Ok(path) = path.build() {
                                    window.paint_path(path, line);
                                }
                            },
                        )
                        .size_full(),
                    ),
            )
        })
        .child(connection_row(
            text::online::AVERAGE_WORST.as_str(),
            stats.map_or("—".into(), |(_, average, worst)| {
                text::online::ms(&average, &worst.round())
            }),
            palette,
        ))
        .child(connection_row(
            text::online::LAST_MOVE_ACCEPTED_IN.as_str(),
            online
                .move_ack
                .map_or("—".into(), |ms| text::online::ms_2(&ms.round())),
            palette,
        ))
        .child(connection_row(
            text::online::DOWNLOADED_THIS_ACCOUNT.as_str(),
            widgets::format_bytes(downloaded),
            palette,
        ))
        .child(div().text_color(palette.text_muted).child(
            text::online::measured_against_lichess_org_every_s(
                crate::state::PRESENCE_EVERY.as_secs(),
            ),
        ))
}

fn opponent_connection_panel(cx: &App, palette: &Palette) -> Stateful<Div> {
    let online = crate::state::handle(cx).read(cx);
    let game = online.game();
    let name = text::said(&game.opponent);
    let them = game.opponent_id.to_lowercase();
    let entry = online
        .presence
        .as_ref()
        .and_then(|report| report.users.get(&them));
    let (status, signal) = if game.opponent_gone {
        (text::online::DISCONNECTED.to_string(), "—".to_string())
    } else {
        match entry {
            None => (text::online::CHECKING.to_string(), "—".to_string()),
            Some(entry) => (
                if entry.online {
                    text::online::ONLINE.to_string()
                } else {
                    text::OFFLINE.to_string()
                },
                entry
                    .signal
                    .as_ref()
                    .and_then(serde_json::Number::as_u64)
                    .filter(|signal| (1..=4).contains(signal))
                    .map_or("—".into(), |signal| {
                        text::online::of_4(QUALITY[signal as usize], signal)
                    }),
            ),
        }
    };
    v_flex()
        .id("opponent-connection-panel")
        .w(px(220.))
        .gap(space::S)
        .text_size(font::SMALL)
        .aria_label(text::online::s_connection(&name))
        .child(div().font_weight(FontWeight::MEDIUM).child(name))
        .child(connection_row(
            text::online::STATUS.as_str(),
            status,
            palette,
        ))
        .child(connection_row(
            text::online::SIGNAL.as_str(),
            signal,
            palette,
        ))
        .child(
            div()
                .text_color(palette.text_muted)
                .child(text::online::AS_REPORTED_BY_LICHESS),
        )
}

pub(super) fn connection(
    online: &OnlineState,
    mine: bool,
    palette: &Palette,
) -> Option<AnyElement> {
    if online.phase() != Phase::Playing || online.correspondence() {
        return None;
    }
    let report = online.presence.as_ref();
    let (text, color) = if mine {
        let me = online.account().to_lowercase();
        match online.latency.last() {
            None => (text::online::MEASURING.to_string(), palette.text_muted),
            Some(ms) => {
                let offline = report
                    .and_then(|r| r.users.get(&me))
                    .is_some_and(|entry| !entry.online);
                (
                    text::online::status_ping(
                        if offline {
                            text::OFFLINE
                        } else {
                            text::online::ONLINE
                        },
                        &ms.round(),
                    ),
                    if offline {
                        palette.error
                    } else {
                        palette.success
                    },
                )
            }
        }
    } else if online.game().opponent_gone {
        (text::online::AWAY.to_string(), palette.warning)
    } else {
        let them = online.game().opponent_id.to_lowercase();
        match report.and_then(|r| r.users.get(&them)) {
            Some(entry) => {
                if entry.online {
                    (text::online::ONLINE.to_string(), palette.success)
                } else {
                    (text::OFFLINE.to_string(), palette.error)
                }
            }
            _ => (text::online::CHECKING.to_string(), palette.text_muted),
        }
    };
    let palette = *palette;
    Some(
        HoverCard::new(if mine {
            "own-connection"
        } else {
            "opponent-connection"
        })
        .open_delay(std::time::Duration::from_millis(200))
        .trigger(
            h_flex()
                .gap(space::S)
                .text_size(font::SMALL)
                .font_weight(FontWeight::NORMAL)
                .text_color(color)
                .child(div().size(px(8.)).rounded_full().bg(color))
                .child(text),
        )
        .content(move |_, _, cx| {
            if mine {
                own_connection_panel(cx, &palette)
            } else {
                opponent_connection_panel(cx, &palette)
            }
        })
        .into_any_element(),
    )
}

impl OnlinePage {
    pub(super) fn connection_actions(online: &OnlineState) -> Div {
        let has_game = !online.id().is_empty();
        let id = online.id().to_string();
        let failure = connection_failure(online);
        let reconnect = matches!(
            failure,
            Failure::Interrupted | Failure::Checking | Failure::Elsewhere
        );
        let gone = matches!(failure, Failure::Refused);
        h_flex()
            .gap(space::S)
            .when(reconnect, |row| {
                row.child(
                    Button::new("online-reconnect")
                        .primary()
                        .icon(icon("refresh-cw"))
                        // gpui-lints: allow(icon_per_label) reconnects the game, not the account
                        .label(text::online::RECONNECT)
                        .loading(online.busy)
                        .on_click(|_, _, cx| {
                            crate::state::handle(cx).update(cx, |online, cx| online.reconnect(cx))
                        }),
                )
            })
            .when(gone && has_game, |row| {
                row.child(
                    Button::new("online-watch")
                        .primary()
                        .label(text::PAGE_WATCH)
                        .on_click(move |_, window, cx| {
                            crate::state::handle(cx).update(cx, |online, cx| online.stop(cx));
                            follow(Link::WatchGame(id.clone()), window, cx)
                        }),
                )
            })
            .when(!gone, |row| {
                row.child(
                    Button::new("online-accounts")
                        .map(|button| {
                            if matches!(failure, Failure::Login) {
                                button.primary()
                            } else {
                                button.outline()
                            }
                        })
                        .label(text::online::ACCOUNT_SETTINGS)
                        .on_click(|_, window, cx| {
                            kchess_ui_nav::shell::open_settings(
                                kchess_ui_nav::sections::Section::Accounts,
                                window,
                                cx,
                            )
                        }),
                )
            })
            .when(!has_game || gone, |row| {
                row.child(
                    Button::new("online-another")
                        .ghost()
                        .label(text::online::FIND_ANOTHER_GAME)
                        .on_click(|_, _, cx| {
                            crate::state::handle(cx).update(cx, |online, cx| online.stop(cx))
                        }),
                )
            })
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Failure {
    Checking,
    Login,
    Refused,
    Interrupted,
    Elsewhere,
}

impl Failure {
    pub(super) fn title(self) -> &'static str {
        match self {
            Failure::Checking => text::online::CHECKING_GAME_STATUS.as_str(),
            Failure::Login => text::online::SIGN_IN_AGAIN.as_str(),
            Failure::Refused => text::online::LICHESS_WONT_OPEN_THIS_GAME_HERE.as_str(),
            Failure::Interrupted => text::online::CONNECTION_INTERRUPTED.as_str(),
            Failure::Elsewhere => text::online::OPEN_ON_ANOTHER_DEVICE.as_str(),
        }
    }
}

pub(super) fn connection_failure(online: &OnlineState) -> Failure {
    let phase = online
        .game()
        .connection
        .as_ref()
        .map(|connection| connection.phase);
    match (phase, online.game().failure) {
        (Some(OnlinePhase::Checking), _) => Failure::Checking,
        (Some(OnlinePhase::AuthRequired), _) | (_, Some(ErrorKind::Login)) => Failure::Login,
        (_, Some(ErrorKind::Refused | ErrorKind::NotFound)) => Failure::Refused,
        (_, Some(ErrorKind::Elsewhere)) => Failure::Elsewhere,
        _ => Failure::Interrupted,
    }
}

#[cfg(test)]
mod tests {
    use super::{lichess_signal_from_latency, ping_points, ping_stats};

    #[test]
    fn a_ping_is_rated_as_lichess_rates_it() {
        let rated = [20., 150., 300., 500.].map(lichess_signal_from_latency);
        assert_eq!(rated, [4, 3, 2, 1]);
    }

    #[test]
    fn pings_read_as_the_latest_the_average_and_the_worst() {
        assert_eq!(ping_stats(&[]), None);
        assert_eq!(ping_stats(&[40., 101., 60.]), Some((60., 67., 101.)));
    }

    #[test]
    fn the_ping_graph_spans_its_width_and_puts_the_worst_at_the_top() {
        assert!(ping_points(&[50.]).is_empty(), "one ping draws no line");
        assert_eq!(ping_points(&[0., 400.]), [(0., 1.), (1., 0.)]);
        assert_eq!(
            ping_points(&[100., 100.])[0],
            (0., 0.5),
            "small pings stay low"
        );
    }
}
