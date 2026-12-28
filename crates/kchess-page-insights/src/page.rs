use super::*;
use kchess_ui::text;

const SPEEDS: [(&str, kchess_ui::text::Message); 6] = [
    ("all", text::insights::ALL_SPEEDS),
    ("bullet", text::SPEED_BULLET),
    ("blitz", text::SPEED_BLITZ),
    ("rapid", text::SPEED_RAPID),
    ("classical", text::SPEED_CLASSICAL),
    ("correspondence", text::SPEED_CORRESPONDENCE),
];
const PERIODS: [(&str, kchess_ui::text::Message); 4] = [
    ("all", text::insights::ALL_TIME),
    ("30", text::insights::LAST_30_DAYS),
    ("90", text::insights::LAST_90_DAYS),
    ("365", text::insights::LAST_YEAR),
];
const RATED: [(&str, kchess_ui::text::Message); 3] = [
    ("all", text::insights::RATED_AND_CASUAL),
    ("rated", text::insights::RATED_ONLY),
    ("casual", text::insights::CASUAL_ONLY),
];
const PLAYER: &str = "db:";

impl InsightsPage {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> InsightsPage {
        let mut select = |items: &'static [(&'static str, text::Message)]| {
            let state = cx.new(|cx| {
                kchess_ui::relabel::select(move |_| Choice::list(items), None, window, cx)
            });
            state.update(cx, |state, cx| {
                state.set_selected_value(&SharedString::from("all"), window, cx)
            });
            state
        };
        let speed = select(&SPEEDS);
        let period = select(&PERIODS);
        let rated = select(&RATED);
        let variant = cx.new(|cx| {
            let mut state = SelectState::new(
                vec![Choice::new("standard", text::insights::STANDARD)],
                None,
                window,
                cx,
            );
            state.set_selected_value(&SharedString::from("standard"), window, cx);
            state
        });
        let account_select = cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));
        kchess_ui::relabel::on_change(window, cx, |page: &mut Self, window, cx| {
            page.variant_keys.clear();
            page.sync_variants(window, cx);
        });
        let accounts = accounts::handle(cx);
        let mut subscriptions: Vec<Subscription> = [&speed, &period, &rated, &variant]
            .into_iter()
            .map(|select| {
                cx.subscribe(select, |this, _, _: &SelectEvent<Vec<Choice>>, cx| {
                    this.load(cx)
                })
            })
            .collect();
        subscriptions.push(cx.subscribe(
            &account_select,
            |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                if let SelectEvent::Confirm(Some(account)) = event {
                    this.account = account.to_string();
                    this.load(cx);
                }
            },
        ));
        subscriptions.push(
            cx.observe_in(&accounts, window, |this, accounts, window, cx| {
                let syncing = accounts.read(cx).syncing();
                let ended = std::mem::replace(&mut this.syncing, syncing) && !syncing;
                this.sync_accounts(window, cx);
                if ended {
                    this.load(cx);
                }
            }),
        );
        let page = cx.weak_entity();
        subscriptions.push(kchess_ui_app::core::profile_changes(
            cx,
            &[ProfileArea::LichessGames],
            move |cx| {
                page.update(cx, |this, cx| this.show_first_games(cx)).ok();
            },
        ));
        let databases = cx.global::<GameDbHandle>().0.clone();
        subscriptions.push(cx.observe_in(&databases, window, |this, _, window, cx| {
            this.sync_accounts(window, cx)
        }));
        let mut page = InsightsPage {
            area: Measured::default(),
            account: String::new(),
            offered: Vec::new(),
            account_select,
            speed,
            period,
            rated,
            variant,
            variant_keys: vec!["standard".into()],
            report: None,
            loading: Loading::default(),
            syncing: accounts.read(cx).syncing(),
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        page.sync_accounts(window, cx);
        page
    }

    fn sources(cx: &App) -> Vec<(String, String)> {
        let accounts = accounts::handle(cx).read(cx);
        let players = cx
            .global::<GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)
            .iter()
            .filter(|database| database.player.is_some())
            .map(|database| (format!("{PLAYER}{}", database.id), database.name.clone()))
            .collect::<Vec<_>>();
        accounts
            .with_chesscom()
            .into_iter()
            .map(|name| {
                let label = accounts::account_label(&name);
                (name, label)
            })
            .chain(players)
            .collect()
    }

    pub(crate) fn player_database(&self) -> Option<&str> {
        self.account.strip_prefix(PLAYER)
    }

    fn show_first_games(&mut self, cx: &mut Context<Self>) {
        let shows_games = self.report.as_ref().is_some_and(|report| report.total > 0);
        if !shows_games && self.player_database().is_none() {
            self.load(cx);
        }
    }

    fn sync_accounts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sources = Self::sources(cx);
        if sources == self.offered {
            return;
        }
        let items: Vec<Choice> = sources
            .iter()
            .map(|(value, label)| Choice::new(value.clone(), label.clone()))
            .collect();
        self.account_select
            .update(cx, |select, cx| select.set_items(items, window, cx));
        let names: Vec<String> = sources.iter().map(|(value, _)| value.clone()).collect();
        self.offered = sources;
        if !names.contains(&self.account) {
            self.account = accounts::handle(cx)
                .read(cx)
                .active(cx)
                .or_else(|| names.first().cloned())
                .unwrap_or_default();
            let chosen = SharedString::from(self.account.clone());
            self.account_select.update(cx, |select, cx| {
                select.set_selected_value(&chosen, window, cx)
            });
            self.load(cx);
        }
        cx.notify();
    }

    fn chosen(select: &Choices, cx: &App) -> String {
        select
            .read(cx)
            .selected_value()
            .map_or("all".into(), |value| value.to_string())
    }

    #[doc(hidden)]
    pub fn query(&self, cx: &App) -> InsightsQueryFields {
        self.filters(cx).of(&self.account)
    }

    fn filters(&self, cx: &App) -> InsightsFiltersFields {
        let speed = Self::chosen(&self.speed, cx);
        InsightsFiltersFields {
            speed: Speed::ALL
                .iter()
                .copied()
                .find(|choice| choice.as_str() == speed),
            rated: match Self::chosen(&self.rated, cx).as_str() {
                "rated" => Some(true),
                "casual" => Some(false),
                _ => None,
            },
            days: Self::chosen(&self.period, cx).parse().ok(),
            variant: Variant::from_key(&Self::chosen(&self.variant, cx))
                .filter(|variant| !variant.is_standard()),
        }
    }

    pub(crate) fn load(&mut self, cx: &mut Context<Self>) {
        kchess_ui::with_window(cx, Self::sync_variants);
        if self.account.is_empty() {
            self.loading.stop();
            self.report = None;
            cx.notify();
            return;
        }
        let core = cx.global::<AppCore>();
        let call = match self.player_database() {
            Some(database) => core
                .lookup(calls::build(|| {
                    Ok(calls::GameDbInsights {
                        database: DatabaseId::new(database.to_string())?,
                        filters: InsightsFilters::new(self.filters(cx))?,
                    })
                }))
                .boxed_local(),
            None => core
                .lookup(calls::build(|| {
                    Ok(calls::Insights {
                        query: InsightsQuery::new(self.query(cx))?,
                    })
                }))
                .boxed_local(),
        };
        self.loading.load(
            cx,
            "insights",
            |this: &mut Self| &mut this.loading,
            call,
            |this, answer, cx| {
                if let Ok(report) = answer {
                    this.report = Some(report);
                    kchess_ui::with_window(cx, Self::sync_variants);
                }
            },
        );
        cx.notify();
    }

    fn sync_variants(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = Self::chosen(&self.variant, cx);
        let mut keys = vec!["standard".to_string()];
        for key in self
            .report
            .iter()
            .flat_map(|report| &report.variants)
            .map(|variant| variant.as_str().to_string())
            .chain((chosen != "standard" && chosen != "all").then_some(chosen.clone()))
        {
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        if keys == self.variant_keys {
            return;
        }
        let items: Vec<Choice> = keys
            .iter()
            .map(|key| Choice::new(key.clone(), variant_label(key)))
            .collect();
        self.variant.update(cx, |select, cx| {
            select.set_items(items, window, cx);
            select.set_selected_value(&SharedString::from(chosen), window, cx);
        });
        self.variant_keys = keys;
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn loaded(&self) -> bool {
        self.report.is_some() && !self.loading.busy()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn settled(&self) -> bool {
        self.loaded() && !self.syncing
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn error(&self) -> Option<String> {
        self.loading.error().map(String::from)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn report_total(&self) -> Option<f64> {
        self.report.as_ref().map(|report| report.total as f64)
    }

    pub(crate) fn shown(&mut self, cx: &mut Context<Self>) {
        if self.report.is_some() {
            self.load(cx);
        }
    }
}
