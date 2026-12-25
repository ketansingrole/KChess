use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _, v_flex};
use gpui_kit::*;
use kchess_contracts::types::{GameSite, PlayerGames, PlayerGamesFields, Speed};
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::direction::h_flex;
use kchess_ui::relabel::Placeholder as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui_board::widgets;
use kchess_ui_data::player_search::{self, NameField, NameGroup, NameMatches};

use crate::game_db::GameDbHandle;
use crate::theme::Palette;
use crate::widgets::{Choice, Pill};

const SITES: [GameSite; 2] = [GameSite::Lichess, GameSite::Chesscom];
const PERIODS: [(&str, kchess_ui::text::Message); 5] = [
    ("all", text::database::ALL_GAMES),
    ("1", text::database::THIS_MONTH),
    ("3", text::database::LAST_3_MONTHS),
    ("12", text::database::LAST_12_MONTHS),
    ("36", text::database::LAST_3_YEARS),
];
const DEFAULT_PERIOD: &str = "12";
const CHESSCOM_SPEEDS: [Speed; 4] = [
    Speed::Bullet,
    Speed::Blitz,
    Speed::Rapid,
    Speed::Correspondence,
];

fn site_label(site: GameSite) -> &'static str {
    match site {
        GameSite::Lichess => text::NAV_LICHESS.as_str(),
        GameSite::Chesscom => "Chess.com",
    }
}

fn speeds(site: GameSite) -> &'static [Speed] {
    match site {
        GameSite::Lichess => Speed::ALL,
        GameSite::Chesscom => &CHESSCOM_SPEEDS,
    }
}

fn speed_label(site: GameSite, speed: Speed) -> &'static str {
    match (site, speed) {
        (GameSite::Chesscom, Speed::Correspondence) => text::database::DAILY.as_str(),
        _ => widgets::speed_label(speed),
    }
}

fn starting_with(groups: Vec<NameGroup>, typed: &str) -> Vec<NameGroup> {
    let typed = typed.trim().to_lowercase();
    groups
        .into_iter()
        .map(|mut group| {
            group
                .names
                .retain(|name| name.to_lowercase().starts_with(&typed));
            group
        })
        .collect()
}

fn toggle(speeds: &mut Vec<Speed>, speed: Speed) {
    if let Some(at) = speeds.iter().position(|chosen| *chosen == speed) {
        speeds.remove(at);
    } else {
        speeds.push(speed);
    }
}

pub(crate) fn open(earlier: Option<PlayerGames>, window: &mut Window, cx: &mut App) {
    let dialog = cx.new(|cx| PlayerDialog::new(earlier, window, cx));
    widgets::open_dialog(window, cx, move |dialog_box, _, _| {
        let submit = dialog.clone();
        dialog_box
            .title(text::database::DOWNLOAD_A_PLAYERS_GAMES)
            .w(DialogSize::Small)
            .child(dialog.clone())
            .on_ok(move |_, window, cx| {
                submit.update(cx, |dialog, cx| {
                    if dialog.can_download(cx) {
                        dialog.download(window, cx)
                    }
                });
                false
            })
    });
}

pub(crate) struct PlayerDialog {
    site: GameSite,
    username: Entity<InputState>,
    period_select: Entity<SelectState<Vec<Choice>>>,
    months: Option<u32>,
    speeds: Vec<Speed>,
    rated: bool,
    names: NameMatches,
    picked: Option<String>,
    error: Option<kchess_contracts::said::Said>,
    _subscriptions: Vec<Subscription>,
}

impl PlayerDialog {
    fn new(earlier: Option<PlayerGames>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let username = cx.new(|cx| {
            InputState::new(window, cx).placeholder_in_language(
                text::database::USERNAME,
                window,
                cx,
            )
        });
        let period_select = cx.new(|cx| SelectState::new(Choice::list(&PERIODS), None, window, cx));
        let mut dialog = PlayerDialog {
            site: GameSite::Lichess,
            username,
            period_select,
            months: DEFAULT_PERIOD.parse().ok(),
            speeds: Vec::new(),
            rated: true,
            names: NameMatches::default(),
            picked: None,
            error: None,
            _subscriptions: Vec::new(),
        };
        let period = match &earlier {
            Some(earlier) => {
                dialog.site = earlier.site;
                dialog.months = earlier.months;
                dialog.speeds = earlier.speeds.clone().unwrap_or_default();
                dialog.rated = earlier.rated;
                dialog.username.update(cx, |input, cx| {
                    input.set_value(earlier.username.clone(), window, cx)
                });
                earlier
                    .months
                    .map_or_else(|| "all".to_string(), |months| months.to_string())
            }
            None => DEFAULT_PERIOD.to_string(),
        };
        dialog.period_select.update(cx, |state, cx| {
            state.set_selected_value(&SharedString::from(period), window, cx)
        });
        dialog._subscriptions = vec![
            cx.subscribe(
                &dialog.period_select,
                |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                    if let SelectEvent::Confirm(Some(value)) = event {
                        this.months = value.parse::<u32>().ok();
                        cx.notify();
                    }
                },
            ),
            cx.observe(&dialog.username, |this, _, cx| {
                this.error = None;
                cx.notify();
            }),
            player_search::follow_name_field(
                &dialog.username,
                |dialog: &mut Self| &mut dialog.names,
                false,
                window,
                cx,
                |this, field, window, cx| match field {
                    NameField::Changed => this.search_names(cx),
                    NameField::Entered(Some(name)) => this.pick(name, window, cx),
                    NameField::Entered(None) => {}
                },
            ),
        ];
        dialog
            .username
            .update(cx, |input, cx| input.focus(window, cx));
        dialog
    }

    fn choose_site(&mut self, site: GameSite, cx: &mut Context<Self>) {
        self.site = site;
        self.speeds.retain(|speed| speeds(site).contains(speed));
        self.error = None;
        self.search_names(cx);
        cx.notify();
    }

    fn search_names(&mut self, cx: &mut Context<Self>) {
        if self.site != GameSite::Lichess {
            self.names.forget();
            return;
        }
        let typed = self.username.read(cx).value().to_string();
        let picked = self.picked.clone();
        self.names.search(
            &typed,
            picked.as_deref(),
            |dialog: &mut Self| &mut dialog.names,
            cx,
        );
    }

    fn pick(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.picked = Some(name.clone());
        self.names.clear();
        self.username
            .update(cx, |input, cx| input.set_value(name, window, cx));
        cx.notify();
    }

    fn known_names(&self, cx: &App) -> Vec<NameGroup> {
        let accounts = kchess_ui_app::accounts::handle(cx).read(cx);
        let groups = match self.site {
            GameSite::Lichess => vec![
                NameGroup::new(
                    text::database::YOURS.as_str(),
                    "player-yours",
                    accounts.connected(),
                ),
                NameGroup::new(
                    text::database::RECENT.as_str(),
                    "player-recent",
                    player_search::recent(GameSite::Lichess, cx),
                ),
                NameGroup::new(
                    text::PAGE_FRIENDS.as_str(),
                    "player-followed",
                    accounts
                        .tracked()
                        .into_iter()
                        .map(|account| account.username)
                        .collect(),
                ),
            ],
            GameSite::Chesscom => vec![
                NameGroup::new(
                    text::database::RECENT.as_str(),
                    "player-recent",
                    player_search::recent(GameSite::Chesscom, cx),
                ),
                NameGroup::new(
                    text::database::SYNCED.as_str(),
                    "player-synced",
                    accounts
                        .chesscom()
                        .iter()
                        .map(|account| account.username.clone())
                        .collect(),
                ),
            ],
        };
        starting_with(groups, self.username.read(cx).value().as_ref())
    }

    fn toggle_speed(&mut self, speed: Speed, cx: &mut Context<Self>) {
        toggle(&mut self.speeds, speed);
        cx.notify();
    }

    fn request(&self, cx: &App) -> PlayerGamesFields {
        PlayerGamesFields {
            site: self.site,
            username: self.username.read(cx).value().trim().to_string(),
            months: self.months,
            speeds: (!self.speeds.is_empty()).then(|| self.speeds.clone()),
            rated: self.rated,
        }
    }

    fn can_download(&self, cx: &App) -> bool {
        !self.username.read(cx).value().trim().is_empty()
            && !cx.global::<GameDbHandle>().0.read(cx).busy(cx)
    }

    fn download(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let request = match PlayerGames::new(self.request(cx)).map_err(|refusal| refusal.said) {
            Ok(request) => request,
            Err(refusal) => {
                self.error = Some(refusal);
                cx.notify();
                return;
            }
        };
        window.close_dialog(cx);
        kchess_ui_data::game_db::with_room(
            None,
            text::database::DOWNLOAD_ANYWAY.as_str(),
            window,
            cx,
            move |_, cx| {
                let db = cx.global::<GameDbHandle>().0.clone();
                db.update(cx, |db, cx| db.install_player(request.clone(), cx));
            },
        );
    }

    fn render_speeds(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let any = widgets::toggle_button(
            "player-speed-any",
            text::database::ANY_SPEED,
            self.speeds.is_empty(),
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.speeds.clear();
            cx.notify();
        }));
        h_flex()
            .flex_wrap()
            .gap(space::XS)
            .child(any)
            .children(speeds(self.site).iter().map(|&speed| {
                widgets::toggle_button(
                    SharedString::from(format!("player-speed-{}", speed.as_str())),
                    speed_label(self.site, speed),
                    self.speeds.contains(&speed),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_speed(speed, cx)))
            }))
    }
}

impl Render for PlayerDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let can_download = self.can_download(cx);
        let chosen = SITES
            .iter()
            .position(|site| *site == self.site)
            .unwrap_or_default();
        let dialog = cx.entity().downgrade();
        let sites = widgets::pills(
            "player-site",
            SITES
                .iter()
                .map(|site| Pill {
                    icon: None,
                    label: SharedString::new_static(site_label(*site)),
                    badge: None,
                    disabled: false,
                })
                .collect(),
            chosen,
            move |index, _, cx| {
                if let Some(&site) = SITES.get(index) {
                    dialog
                        .update(cx, |this, cx| this.choose_site(site, cx))
                        .ok();
                }
            },
            true,
            &palette,
        );
        let rated = {
            let dialog = cx.entity().downgrade();
            widgets::labelled_switch(
                "player-rated",
                text::database::RATED_GAMES_ONLY,
                self.rated,
                false,
                move |on, _, cx| {
                    let on = *on;
                    dialog
                        .update(cx, |this, cx| {
                            this.rated = on;
                            cx.notify();
                        })
                        .ok();
                },
            )
        };
        let typed = self.username.read(cx).value().to_string();
        let field = Input::new(&self.username)
            .aria_label(text::database::USERNAME)
            .into_any_element();
        let search = player_search::name_search(
            player_search::NameSearch {
                id: "player-match",
                field,
                typed: &typed,
                typed_hint: None,
                known: self.known_names(cx),
                shown: Some(typed.as_str()),
            },
            &self.names,
            |dialog: &mut Self| &mut dialog.names,
            |dialog, name, window, cx| dialog.pick(name, window, cx),
            &palette,
            cx,
        );
        v_flex()
            .gap(space::M)
            .child(sites)
            .child(search)
            .child(
                div().w(px(200.)).child(
                    Select::new(&self.period_select)
                        .small()
                        .accessibility_label(text::database::PERIOD),
                ),
            )
            .child(self.render_speeds(cx))
            .child(rated)
            .child(widgets::dialog_footer(
                self.error
                    .as_ref()
                    .map(|error| ("player-error", text::said(error).into())),
                None,
                [
                    Button::new("player-cancel")
                        .ghost()
                        .label(text::CANCEL)
                        .on_click(|_, window, cx| window.close_dialog(cx))
                        .into_any_element(),
                    Button::new("player-download")
                        .primary()
                        .icon(kchess_ui::icon("download"))
                        .label(text::database::DOWNLOAD_2)
                        .disabled(!can_download)
                        .on_click(cx.listener(|this, _, window, cx| this.download(window, cx)))
                        .into_any_element(),
                ],
                &palette,
            ))
    }
}
