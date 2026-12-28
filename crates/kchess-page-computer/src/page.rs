use super::*;

impl Focusable for ComputerPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl ComputerPage {
    fn follow_level(
        level: &Entity<SelectState<Vec<SharedString>>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Subscription {
        cx.subscribe_in(
            level,
            window,
            |this, state, event: &SelectEvent<Vec<SharedString>>, _, cx| {
                let SelectEvent::Confirm(Some(_)) = event else {
                    return;
                };
                if let Some(row) = state.read(cx).selected_index(cx).map(|index| index.row)
                    && let Some(id) = this.levels.get(row)
                {
                    let id = *id;
                    this.step(ComputerInput::SetLevel(id), cx);
                    this.changed(cx);
                }
            },
        )
    }

    fn show_save_failures_until_one_succeeds(cx: &mut Context<Self>) -> Subscription {
        cx.observe(&cx.global::<PlayedHandle>().0.clone(), |_, _, cx| {
            cx.notify()
        })
    }

    fn follow_assistance(cx: &mut Context<Self>) -> Subscription {
        cx.observe(&kchess_ui_board::live_game::handle(cx), |this, live, cx| {
            let allowed = live.read(cx).assistance_allowed();
            if allowed != this.allowed {
                this.allowed = allowed;
                this.availability(cx);
            }
        })
    }

    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> ComputerPage {
        let started = Instant::now();
        let host = Host {
            now: 0.,
            allowed: true,
            ready: false,
        };
        let game = match ComputerGame::resume(None, &host) {
            Ok(game) => game,
            Err(cause) => panic!("a new computer game always starts: {cause}"),
        };
        let board = cx
            .new(|_| ChessBoard::new(view::board_state(game.setup(), &[], 0, game.color(), None)));
        let (levels, _) = level_choices(cx);
        let selected = levels.iter().position(|id| *id == game.level());
        let level = cx.new(|cx| {
            kchess_ui::relabel::select(
                |cx| level_choices(cx).1,
                selected.map(IndexPath::new),
                window,
                cx,
            )
        });
        let (moves, typed) = MoveBox::new(Self::typed_move, window, cx);
        let voice = kchess_ui_board::voice::handle(cx);
        let subscriptions = vec![
            cx.subscribe_in(
                &board,
                window,
                |this, _, event: &BoardEvent, _, cx| match event {
                    BoardEvent::Move(uci) => this.play(uci, cx),
                    BoardEvent::Select(_) if this.engine_opening == EngineOpening::NotPlaying => {
                        this.engine_opening = EngineOpening::Wanted;
                        this.open_engine_early(cx);
                    }
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &voice,
                window,
                |this, _, event: &kchess_ui_board::voice::VoiceEvent, window, cx| {
                    this.voice_heard(event, window, cx)
                },
            ),
            cx.observe(&voice, |_, _, cx| cx.notify()),
            Self::show_save_failures_until_one_succeeds(cx),
            Self::follow_level(&level, window, cx),
            Self::follow_assistance(cx),
            cx.subscribe_in(
                &cx.global::<SettingsHandle>().0.clone(),
                window,
                |this, _, _: &crate::settings::SettingsChanged, _, cx| this.after_change(cx),
            ),
            typed,
        ];
        let mut page = ComputerPage {
            session: new_session(game),
            end_sound: crate::sound::EndSound::default(),
            board,
            level,
            levels,
            moves,
            started,
            engine: Engine::Checking,
            engine_checks: crate::loading::Epoch::default(),
            engine_opening: EngineOpening::NotPlaying,
            allowed: kchess_ui_board::live_game::handle(cx)
                .read(cx)
                .assistance_allowed(),
            saver: SessionSaver::start(
                SessionKind::Computer,
                &[HistoryKind::Computer.session()],
                window,
                cx,
            ),
            search: None,
            ticker: None,
            low_time: Default::default(),
            faces: Faces::default(),
            error: None,
            pending: None,
            history: None,
            voice: kchess_ui_board::voice::moves::VoiceMoves::new(
                kchess_ui_board::voice::VoiceSource::Computer,
                cx,
            ),
            asked: None,
            flipped: false,
            layout: PlayLayout::new(cx),
            exporter: cx.new(|_| Exporter::default()),
            focus: cx.focus_handle(),
            wheel: Default::default(),
            _subscriptions: subscriptions,
        };
        page.check_engine(cx);
        page
    }

    pub(crate) fn host(&self) -> Host {
        Host {
            now: self.started.elapsed().as_secs_f64() * 1000.,
            allowed: self.allowed,
            ready: self.engine == Engine::Ready,
        }
    }

    fn availability(&mut self, cx: &mut Context<Self>) {
        self.step(ComputerInput::Availability, cx);
        self.after_change(cx);
        self.open_engine_early(cx);
    }

    pub(crate) fn check_engine(&mut self, cx: &mut Context<Self>) {
        self.engine = Engine::Checking;
        cx.notify();
        let check = self.engine_checks.start();
        let status = cx.global::<AppCore>().request(calls::EngineStatus {
            variant: Some(self.game().setup().variant),
        });
        cx.spawn(async move |this, cx| {
            let ready = matches!(status.await, Ok(status) if status.ready);
            this.update(cx, |this, cx| this.engine_checked(check, ready, cx))
                .ok();
        })
        .detach();
    }

    pub(crate) fn engine_checked(
        &mut self,
        check: crate::loading::Turn,
        ready: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.engine_checks.is_current(check) {
            return;
        }
        self.engine = if ready {
            Engine::Ready
        } else {
            self.step(ComputerInput::EngineMissing, cx);
            Engine::Missing
        };
        self.availability(cx);
    }

    pub(crate) fn try_again(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        self.step(ComputerInput::TryAgain, cx);
        self.changed(cx);
    }

    pub(crate) fn log_warn(&self, message: &str) {
        crate::log::write(Level::Warn, "computer-game", message);
    }
}

pub(crate) fn level_choices(cx: &App) -> (Vec<EngineLevel>, Vec<SharedString>) {
    let ids = cx
        .global::<SettingsHandle>()
        .0
        .read(cx)
        .settings
        .core
        .engine_levels
        .clone();
    let labels = ids
        .iter()
        .map(|id| SharedString::from(kchess_ui::text::said(&engine_levels::label(*id))))
        .collect();
    (ids, labels)
}

impl PageView for ComputerPage {
    const PAGE: kchess_ui_nav::page::Page = kchess_ui_nav::page::Page::Computer;

    type Action = Action;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        ComputerPage::new(window, cx)
    }

    fn follow(&mut self, link: Link, window: &mut Window, cx: &mut Context<Self>) {
        if let Link::PlayComputerFrom(setup) = link
            && setup.startable()
        {
            let color = kchess_domain::rules::fen_turn(&setup.fen);
            self.start_from(setup, color, window, cx);
        }
    }

    fn zen(&self, _: &App) -> bool {
        true
    }

    fn actions(&self, _: &App) -> Vec<Action> {
        let mut actions = Vec::new();
        if self.can_takeback() {
            actions.push(Action::TakeBack);
        }
        if self.game().can_redo() {
            actions.push(Action::Redo);
        }
        if self.in_progress() {
            actions.push(Action::Resign);
        }
        actions.extend([Action::NewGame, Action::SwitchSides, Action::Flip]);
        if !self.moves().is_empty() {
            actions.push(Action::CopyPgn);
        }
        if self.can_review() {
            actions.push(Action::Review);
        }
        actions
    }

    fn act(this: &Entity<Self>, action: Action, window: &mut Window, cx: &mut App) {
        this.update(cx, |page, cx| page.act(action, window, cx));
    }
}
