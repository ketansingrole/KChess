use kchess_ui::text;

use super::*;

impl PuzzlesPage {
    pub(super) fn mode(cx: &App) -> PuzzleTrainMode {
        crate::prefs::get(cx)
            .puzzle_mode
            .unwrap_or(PuzzleTrainMode::Practice)
    }

    pub(super) fn sync_accounts(&self, window: &mut Window, cx: &mut Context<Self>) {
        let choices = crate::accounts::account_choices(&self.accounts(cx));
        let account = self.account(cx);
        crate::accounts::fill_account_select(&self.account_select, choices, &account, window, cx);
    }

    pub(super) fn accounts(&self, cx: &App) -> Vec<String> {
        crate::accounts::handle(cx).read(cx).connected()
    }

    pub(super) fn account(&self, cx: &App) -> String {
        let preferred = crate::prefs::get(cx)
            .puzzle_account
            .clone()
            .unwrap_or_default();
        let connected = self.accounts(cx);
        let accounts: Vec<ListedAccount> = connected
            .iter()
            .map(|username| ListedAccount {
                username: Some(username),
                connected: true,
            })
            .collect();
        connected_account_index(&accounts, Some(&preferred))
            .and_then(|index| connected.get(index).cloned())
            .unwrap_or_default()
    }

    fn selection(&self, cx: &App) -> Selection {
        Selection {
            account: self.account(cx),
            angle: crate::prefs::get(cx)
                .puzzle_angle
                .clone()
                .unwrap_or_else(|| "mix".into()),
            difficulty: difficulty(cx),
            color: color(cx),
            mode: Self::mode(cx),
        }
    }

    pub(crate) fn review(&mut self, puzzles: Vec<Puzzle>, cx: &mut Context<Self>) {
        self.reviews = puzzles.into();
        self.next(cx);
    }

    pub(super) fn next(&mut self, cx: &mut Context<Self>) {
        match self.reviews.pop_front() {
            Some(puzzle) => {
                self.retry(puzzle, cx);
                self.reviewing = true;
            }
            None => self.load_next(cx),
        }
    }

    pub(super) fn load_next(&mut self, cx: &mut Context<Self>) {
        self.reviews.clear();
        self.reviewing = false;
        let step = self
            .session
            .load_begin(&self.selection(cx), true, &dates::today_iso());
        self.follow(step, Settle::Load, cx);
        self.sync_board(cx);
    }

    pub(super) fn follow(&mut self, step: Step, settle: Settle, cx: &mut Context<Self>) {
        if let Some(record) = step.record {
            self.record(record, cx);
        }
        let Some(call) = step.call else {
            return;
        };
        let (method, request) = puzzle_request(cx.global::<AppCore>(), &call.request);
        cx.spawn(async move |this, cx| {
            let reply = request.await.map_err(|cause| {
                crate::log::write(
                    Level::Warn,
                    "puzzles",
                    &format!("{method} failed: {}", cause.message),
                );
                Failure {
                    message: cause.said,
                    kind: cause.kind,
                }
            });
            this.update(cx, |this, cx| {
                let selection = this.selection(cx);
                let next = settle.apply(&mut this.session, call.resume, reply, &selection);
                this.follow(next, settle, cx);
                this.sync_board(cx);
            })
            .ok();
        })
        .detach();
    }
}

type Sent = std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<Answer, kchess_contracts::CoreError>>>,
>;

#[derive(serde::Serialize)]
struct KeyedAttempt<'a, T> {
    #[serde(flatten)]
    attempt: &'a T,
    key: String,
}

pub(super) fn keyed(
    attempt: &impl serde::Serialize,
) -> Result<kchess_contracts::types::PuzzleAttemptInput, kchess_contracts::CoreError> {
    as_contract(&KeyedAttempt {
        attempt,
        key: kchess_ui_app::saves::key(),
    })
}

pub(super) fn as_contract<T: serde::de::DeserializeOwned>(
    value: &impl serde::Serialize,
) -> Result<T, kchess_contracts::CoreError> {
    let value = serde_json::to_value(value).map_err(|cause| {
        kchess_contracts::CoreError::wrap(text::puzzles::COULD_NOT_READ_THE_PUZZLE_SESSION, cause)
    })?;
    kchess_contracts::check::check(value).map_err(kchess_contracts::CoreError::new)
}

fn answer<C: kchess_contracts::calls::CoreCall + Send + 'static>(
    core: &AppCore,
    call: Result<C, kchess_contracts::CoreError>,
    read: fn(C::Answer) -> Answer,
) -> Sent
where
    C::Answer: Send,
{
    let sent = call.map(|call| core.request(call));
    Box::pin(async move { sent?.await.map(read) })
}

fn lichess<T>(reply: kchess_contracts::types::Reply<T>, read: impl FnOnce(T) -> Answer) -> Answer {
    reply.done().map_or(Answer::NeedsReconnect, read)
}

fn puzzle_request(core: &AppCore, request: &Request) -> (&'static str, Sent) {
    use kchess_contracts::calls::CoreCall;
    match request {
        Request::LocalPuzzles(query) => (
            calls::LocalPuzzles::METHOD,
            answer(
                core,
                as_contract(query).map(|query| calls::LocalPuzzles { query }),
                Answer::Local,
            ),
        ),
        Request::PuzzleNext(draw) => (
            calls::PuzzleNext::METHOD,
            answer(
                core,
                as_contract(draw).map(|request| calls::PuzzleNext { request }),
                |reply| {
                    lichess(reply, |draw| Answer::Drawn {
                        puzzle: draw.puzzle,
                        rating: draw.glicko.and_then(|glicko| glicko.rating),
                    })
                },
            ),
        ),
        Request::PuzzleSolve(solve) => (
            calls::PuzzleSolve::METHOD,
            answer(
                core,
                as_contract(solve).map(|request| calls::PuzzleSolve { request }),
                |reply| {
                    lichess(reply, |solved| Answer::Solved {
                        rating_diff: solved.rating_diff.flatten().map(|diff| diff as f64),
                    })
                },
            ),
        ),
        Request::PuzzleReplay(query) => (
            calls::PuzzleReplay::METHOD,
            answer(
                core,
                (|| {
                    Ok(calls::PuzzleReplay {
                        account: as_contract(&query.account)?,
                        days: as_contract(&query.days)?,
                        theme: as_contract(&query.theme)?,
                    })
                })(),
                |reply| {
                    lichess(reply, |replay| Answer::Replay {
                        remaining: replay.remaining,
                        name: replay.name,
                    })
                },
            ),
        ),
        Request::PuzzleById(id) => (
            calls::PuzzleById::METHOD,
            answer(
                core,
                as_contract(id).map(|id| calls::PuzzleById { id }),
                |puzzle| Answer::Drawn {
                    puzzle: Some(puzzle),
                    rating: None,
                },
            ),
        ),
    }
}

impl PuzzlesPage {
    fn record(&mut self, attempt: impl serde::Serialize, cx: &mut Context<Self>) {
        let attempt = keyed(&attempt);
        let core = cx.global::<AppCore>().clone();
        let turn = self.progress_reads.start();
        cx.spawn(async move |this, cx| {
            let saved = match attempt {
                Ok(attempt) => {
                    kchess_ui_app::saves::resent_until_answered(&core, cx, || {
                        calls::RecordPuzzleAttempt {
                            attempt: attempt.clone(),
                        }
                    })
                    .await
                }
                Err(cause) => Err(cause),
            };
            match saved {
                Ok(progress) => {
                    this.update(cx, |this, cx| {
                        if this.progress_reads.is_current(turn) {
                            this.progress = progress;
                            cx.notify();
                        }
                    })
                    .ok();
                }
                Err(cause) => crate::log::write(
                    Level::Warn,
                    "puzzles",
                    &format!("recording the attempt failed: {}", cause.message),
                ),
            }
        })
        .detach();
    }

    pub(super) fn report(&mut self, win: bool, detail: Detail, cx: &mut Context<Self>) {
        let step = self
            .session
            .report_begin(win, Some(detail), &self.selection(cx));
        self.follow(step, Settle::Report, cx);
    }

    fn sync_board(&mut self, cx: &mut Context<Self>) {
        let ready = self.session.phase() == Phase::Ready;
        let key = self.session.puzzle_key();
        let shown = self.puzzle.read(cx).puzzle().is_some();
        match self.session.current().cloned() {
            Some(puzzle) if ready && (!shown || key != self.shown_key) => {
                self.shown_key = key;
                let outcome = self.session.state().attempt_outcome;
                self.puzzle
                    .update(cx, |board, cx| board.start(puzzle, outcome, cx));
            }
            _ if !ready => self.puzzle.update(cx, |board, cx| board.clear(cx)),
            _ => {}
        }
        cx.notify();
    }

    pub(super) fn done(&mut self, cx: &mut Context<Self>) {
        let step = self.session.end(&dates::today_iso());
        self.follow(step, Settle::Load, cx);
        let solved = self.puzzle.read(cx).status() == PuzzleStatus::Solved;
        let auto_next = crate::settings::frontend(cx).puzzle_auto_next;
        if solved && auto_next {
            let key = self.session.puzzle_key();
            self.timers.clear();
            self.timers.push(kchess_ui_app::timer::after(
                AUTO_NEXT_DELAY,
                cx,
                move |this, cx| {
                    if this.session.puzzle_key() == key && this.session.phase() == Phase::Ready {
                        this.next(cx);
                    }
                },
            ));
        }
    }

    pub(super) fn stats_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<stats::PuzzleStats> {
        if let Some(stats) = &self.stats {
            return stats.clone();
        }
        let themes = self.theme_list.clone();
        let stats = cx.new(|cx| stats::PuzzleStats::new(themes, window, cx));
        self._subscriptions.push(cx.subscribe_in(
            &stats,
            window,
            |this, view, event: &stats::StatsEvent, window, cx| match event {
                stats::StatsEvent::Train(key) => {
                    let key = key.clone();
                    this.train_theme(&key, window, cx);
                }
                stats::StatsEvent::Replay { theme, days } => {
                    let theme = theme.clone();
                    this.replay_mistakes(*days, &theme, cx);
                }
                stats::StatsEvent::Reconnect => {
                    crate::accounts::handle(cx)
                        .update(cx, |accounts, cx| accounts.connect(window, cx));
                }
                stats::StatsEvent::Account(name) => {
                    crate::prefs::set(cx, ViewPreference::PuzzleAccount(Some(name.clone())));
                    this.sync_accounts(window, cx);
                    let (account, accounts) = (this.account(cx), this.accounts(cx));
                    view.update(cx, |stats, cx| stats.shown(account, accounts, window, cx));
                    this.load_next(cx);
                }
            },
        ));
        self.stats = Some(stats.clone());
        stats
    }

    pub(crate) fn retry(&mut self, puzzle: Puzzle, cx: &mut Context<Self>) {
        Tab::Train.store(cx);
        self.reviewing = false;
        let step = self
            .session
            .retry(puzzle, &self.selection(cx), &dates::today_iso());
        self.follow(step, Settle::Load, cx);
        self.sync_board(cx);
        cx.notify();
    }

    pub(super) fn use_downloaded(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        Tab::Train.store(cx);
        crate::prefs::set(
            cx,
            ViewPreference::PuzzleMode(Some(PuzzleTrainMode::Offline)),
        );
        self.choose_angle("mix", window, cx);
    }

    pub(super) fn choose_mode(&mut self, mode: PuzzleTrainMode, cx: &mut Context<Self>) {
        crate::prefs::set(cx, ViewPreference::PuzzleMode(Some(mode)));
        self.load_next(cx);
    }

    pub(super) fn choose_angle(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        crate::prefs::set(cx, ViewPreference::PuzzleAngle(Some(key.to_string())));
        let key = SharedString::from(key.to_string());
        self.theme_select.update(cx, |state, cx| {
            state.set_selected_value(&key, window, cx);
            if state.selected_value() != Some(&key) {
                state.set_selected_index(Some(IndexPath::default()), window, cx);
            }
        });
        self.stop_replay(cx);
    }

    pub(crate) fn train_theme(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        Tab::Train.store(cx);
        self.choose_angle(key, window, cx);
    }

    pub(super) fn choose_difficulty(
        &mut self,
        key: PuzzleDifficulty,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        crate::prefs::set(cx, ViewPreference::PuzzleDifficulty(Some(key)));
        let index = DIFFICULTIES
            .iter()
            .position(|(value, _)| *value == key)
            .unwrap_or(2);
        self.difficulty_select.update(cx, |state, cx| {
            state.set_selected_index(Some(IndexPath::new(index)), window, cx)
        });
        self.load_next(cx);
    }

    pub(crate) fn choose_opening(key: &str, name: &str, cx: &mut App) {
        crate::prefs::set(
            cx,
            ViewPreference::PuzzleOpening(Some(PuzzleOpening {
                key: key.to_string(),
                name: name.to_string(),
            })),
        );
        crate::prefs::set(cx, ViewPreference::PuzzleAngle(Some(key.to_string())));
        Tab::Train.store(cx);
    }

    pub(crate) fn opening_chosen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.theme_list = theme_items(cx);
        let choices = theme_choices(cx);
        self.theme_select
            .update(cx, |state, cx| state.set_items(choices, window, cx));
        let angle = crate::prefs::get(cx)
            .puzzle_angle
            .clone()
            .unwrap_or_else(|| "mix".into());
        self.choose_angle(&angle, window, cx);
    }

    pub(super) fn replay_mistakes(&mut self, days: u32, theme: &str, cx: &mut Context<Self>) {
        Tab::Train.store(cx);
        let step =
            self.session
                .start_replay(days, theme, &self.selection(cx), true, &dates::today_iso());
        self.follow(step, Settle::Load, cx);
        self.sync_board(cx);
    }

    pub(super) fn stop_replay(&mut self, cx: &mut Context<Self>) {
        let step = self.session.stop_replay(&dates::today_iso());
        self.follow(step, Settle::Load, cx);
        self.load_next(cx);
    }

    pub(super) fn reset_session(&mut self, cx: &mut Context<Self>) {
        let step = self.session.reset_session();
        self.follow(step, Settle::Load, cx);
        cx.notify();
    }
}

pub(super) fn train_theme(key: String, window: &mut Window, cx: &mut App) {
    window.defer(cx, move |window, cx| {
        if let Some(page) = kchess_ui_nav::shell::view::<PuzzlesPage>(cx) {
            page.update(cx, |page, cx| page.train_theme(&key, window, cx));
        }
    });
}

#[derive(Clone, Copy)]
pub(super) enum Settle {
    Load,
    Report,
}

impl Settle {
    fn apply(
        self,
        session: &mut PuzzleSession,
        resume: Resume,
        reply: Reply,
        selection: &Selection,
    ) -> Step {
        match self {
            Settle::Load => session.load_settled(resume, reply, selection, &dates::today_iso()),
            Settle::Report => session.report_settled(resume, reply, selection),
        }
    }
}
