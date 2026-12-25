use futures::FutureExt as _;

use super::*;

pub(super) type Asked = futures::future::LocalBoxFuture<'static, Result<Reply, CoreError>>;

impl OnlineState {
    pub(crate) fn perform(&mut self, op: Op, cx: &mut Context<Self>) -> Task<Option<bool>> {
        if let Op::Start(options) = &op {
            self.sought = Some(Form::asked(options));
        }
        if self.legacy.is_some() {
            return self.perform_on_own_model(op, cx);
        }
        let Some(call) = self.admitted(op, cx) else {
            return Task::ready(None);
        };
        let call = match call {
            Ok(call) => call,
            Err(Refused) => return Task::ready(Some(false)),
        };
        let turn = match &call {
            Call::PlayOnline { .. } | Call::OnlineAction { .. } => self.asks.current(),
            _ => self.asks.start(),
        };
        let (asked, sent) = (call.clone(), now());
        let answer = request(cx.global::<AppCore>(), call);
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            this.update(cx, |this, cx| {
                let current = this.asks.is_current(turn);
                this.answered(&asked, answer, sent, current, cx)
            })
            .unwrap_or(None)
        })
    }

    fn admitted(&mut self, op: Op, cx: &mut Context<Self>) -> Option<Result<Call, Refused>> {
        Some(Ok(match op {
            Op::Start(_) if self.watched.checking() || !self.game().may_start() => {
                return Some(Err(Refused));
            }
            Op::Start(options) => Call::StartOnline(options),
            Op::Stop => {
                self.opening = None;
                self.watched.dismissed();
                self.sync_phase(cx);
                cx.notify();
                Call::CancelOnline
            }
            Op::Reconnect => Call::ResumeOnline,
            Op::Open { account, id } if self.watched.checking() => {
                self.opening = Some(Left { id, account });
                return None;
            }
            Op::Open { account, id } => Call::OpenGame { account, id },
            Op::Move(uci) => {
                let game = self.game();
                if game.phase != GamePhase::Playing || game.id.is_empty() {
                    return None;
                }
                Call::PlayOnline {
                    id: game.id.clone(),
                    uci,
                    after: game.moves.len() as u32,
                }
            }
            Op::Action(action) => {
                let id = self.id().to_string();
                if id.is_empty() {
                    return None;
                }
                Call::OnlineAction { id, action }
            }
            Op::Chat(id) => Call::OnlineChat { id },
        }))
    }

    fn answered(
        &mut self,
        asked: &Call,
        answer: Result<Reply, CoreError>,
        sent: f64,
        current: bool,
        cx: &mut Context<Self>,
    ) -> Option<bool> {
        let starting = matches!(asked, Call::StartOnline(_));
        let on_the_board = match asked {
            Call::PlayOnline { id, .. } => {
                id == self.id() && self.game().phase != GamePhase::Finished
            }
            _ => true,
        };
        match answer {
            Ok(_) => {
                if matches!(asked, Call::PlayOnline { .. }) && on_the_board {
                    self.move_ack = Some((now() - sent).round());
                    cx.notify();
                }
                starting.then_some(current)
            }
            Err(cause) => {
                let said = kchess_ui_app::loading::failure("online-game", &cause);
                if starting && (!current || cause.aborted) {
                    return Some(false);
                }
                if on_the_board {
                    notice(cx, said);
                }
                None
            }
        }
    }

    pub(super) fn load_chat(&mut self, id: String, cx: &mut Context<Self>) {
        if !Self::chat_enabled(cx) {
            return;
        }
        let heard = self.chat.heard();
        let answer = request(cx.global::<AppCore>(), Call::OnlineChat { id: id.clone() });
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            this.update(cx, |this, cx| match answer {
                Ok(Reply::Chat(lines)) if id == this.id() => {
                    this.chat.read(&heard, &lines, now());
                    cx.notify();
                }
                Ok(_) => {}
                Err(cause) => log(&format!("reading the game's chat failed: {cause:#}")),
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn chat_enabled(cx: &App) -> bool {
        !crate::accounts::handle(cx).read(cx).kid_mode(cx)
            && cx
                .try_global::<crate::settings::SettingsHandle>()
                .is_none_or(|settings| settings.0.read(cx).settings.core.online_chat)
    }
}

struct Refused;

pub(super) fn request(core: &AppCore, call: Call) -> Asked {
    let done = |_| Reply::Done;
    match call {
        Call::StartOnline(options) => {
            let request = OnlineGameOptions::new(options)
                .map(|options| core.request(calls::StartOnline { options }));
            reply(async move { request?.await }, |started| Reply::Started {
                challenge: started.url.is_some_and(|url| !url.is_empty()),
            })
        }
        Call::CancelOnline => reply(core.request(calls::CancelOnline {}), done),
        Call::ResumeOnline => reply(core.request(calls::ResumeOnline {}), Reply::Resumed),
        Call::OpenGame { account, id } => reply(
            core.request(calls::build(|| {
                Ok(calls::OpenGame {
                    account: Username::new(account)?,
                    id: GameId::new(id)?,
                })
            })),
            done,
        ),
        Call::PlayOnline { id, uci, after } => reply(
            core.request(calls::build(|| {
                Ok(calls::PlayOnline {
                    id: GameId::new(id)?,
                    r#move: Uci::new(uci)?,
                    after: Some(after),
                })
            })),
            done,
        ),
        Call::OnlineAction { id, action } => reply(
            core.request(calls::build(|| {
                Ok(calls::OnlineAction {
                    id: GameId::new(id)?,
                    action,
                })
            })),
            done,
        ),
        Call::OnlineChat { id } => reply(
            core.request(calls::build(|| {
                Ok(calls::OnlineChat {
                    id: GameId::new(id)?,
                })
            })),
            |lines| {
                Reply::Chat(
                    lines
                        .into_iter()
                        .map(|line| ChatEntry {
                            user: Some(line.user),
                            text: Some(line.text),
                            room: line.room,
                        })
                        .collect(),
                )
            },
        ),
    }
}

fn reply<T: 'static>(
    call: impl Future<Output = Result<T, CoreError>> + 'static,
    read: impl FnOnce(T) -> Reply + 'static,
) -> Asked {
    call.map(|answer| answer.map(read)).boxed_local()
}
