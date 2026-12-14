use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use kchess_domain::color;
use kchess_domain::js;
use kchess_domain::named::Named;
use kchess_domain::online_game::connection::ConnectionEpoch;
use kchess_domain::online_game::model::{
    Call, Ctx, GamePhase, Left, Model, OnlineAction, Op, Outcome, Pending, Reply,
    RequestGeneration, Resumed, Run,
};
use kchess_domain::online_game::server::ServerEvent;

use super::Out;

pub fn call(method: &str, args: &[Value]) -> Option<Out> {
    Some(match method {
        "onlineGameView" => read::<Model>(args, 0).and_then(|model| json_of(&model.view())),
        "onlineGameEvent" => step(args, 2, |model, ctx| {
            Ok(model.event(&ServerEvent::read(argument(args, 1)), ctx))
        }),
        "onlineGameConnection" => step(args, 2, |model, ctx| {
            Ok(model.connection(&read(args, 1)?, ctx))
        }),
        "onlineGameChecking" => step(args, 1, |model, ctx| Ok(model.checking(ctx))),
        "onlineGameReset" => step(args, 1, |model, ctx| {
            let mut run = Run::new(model, ctx);
            run.reset_game();
            Ok(run.done())
        }),
        "onlineGameFinish" => step(args, 2, |model, ctx| {
            let input = argument(args, 1);
            let reason = js::to_string(input.get("reason"));
            let notify = js::truthy(input.get("notify"));
            let mut run = Run::new(model, ctx);
            let winner = js::string(input.get("winner")).and_then(color::from_name);
            run.finish(winner, &Named::from(reason), notify);
            Ok(run.done())
        }),
        "onlineGameBegin" => step(args, 3, |model, ctx| {
            Ok(model.begin(op(argument(args, 1), argument(args, 2))?, ctx))
        }),
        "onlineGameSettle" => step(args, 3, |model, ctx| {
            let pending = pending(argument(args, 1), model.generation.next())?;
            let outcome = argument(args, 2);
            let reply = if outcome.get("ok").and_then(Value::as_bool).unwrap_or(false) {
                let value = outcome.get("value").unwrap_or(&NULL);
                match &pending {
                    Pending::Start { .. } => Reply::Started {
                        challenge: js::truthy(value.get("url")),
                    },
                    Pending::Reconnect { .. } => {
                        Reply::Resumed(js::truthy(Some(value)).then(|| Resumed {
                            id: js::to_string(value.get("id")),
                            account: js::to_string(value.get("account")),
                        }))
                    }
                    Pending::Chat { .. } => {
                        Reply::Chat(serde_json::from_value(value.clone()).unwrap_or_default())
                    }
                    _ => Reply::Done,
                }
            } else {
                Reply::Failed
            };
            Ok(model.settle(&pending, reply, ctx))
        }),
        _ => return None,
    })
}

static NULL: Value = Value::Null;

fn argument(args: &[Value], i: usize) -> &Value {
    args.get(i).unwrap_or(&NULL)
}

fn read<T: DeserializeOwned>(args: &[Value], i: usize) -> Result<T, String> {
    serde_json::from_value(argument(args, i).clone()).map_err(|e| e.to_string())
}

fn json_of(value: &impl serde::Serialize) -> Out {
    serde_json::to_value(value).map_err(|e| e.to_string())
}

fn step(
    args: &[Value],
    i: usize,
    body: impl FnOnce(&mut Model, &Ctx) -> Result<Outcome, String>,
) -> Out {
    let mut model: Model = read(args, 0)?;
    let ctx: Ctx = read(args, i)?;
    let outcome = body(&mut model, &ctx)?;
    let mut out = json_of(&outcome)?;
    if let Some(call) = &outcome.call {
        let (method, args) = method_and_args(call);
        out["call"] = json!({ "method": method, "args": args });
    }
    out["state"] = json_of(&model)?;
    Ok(out)
}

fn method_and_args(call: &Call) -> (&'static str, Vec<Value>) {
    match call {
        Call::StartOnline(options) => ("startOnline", vec![json!(options)]),
        Call::CancelOnline => ("cancelOnline", Vec::new()),
        Call::ResumeOnline => ("resumeOnline", Vec::new()),
        Call::OpenGame { account, id } => ("openGame", vec![json!(account), json!(id)]),
        Call::PlayOnline { id, uci, .. } => ("playOnline", vec![json!(id), json!(uci)]),
        Call::OnlineAction { id, action } => ("onlineAction", vec![json!(id), json!(action)]),
        Call::OnlineChat { id } => ("onlineChat", vec![json!(id)]),
    }
}

fn text(value: Option<&Value>) -> String {
    js::string(value).unwrap_or("").to_string()
}

fn action(name: &str) -> Result<OnlineAction, String> {
    OnlineAction::from_key(name).ok_or_else(|| format!("unknown online action {name}"))
}

fn unknown(op: &str) -> String {
    format!("unknown online game operation {op}")
}

fn op(name: &Value, input: &Value) -> Result<Op, String> {
    Ok(match js::string(Some(name)).unwrap_or("") {
        "start" => {
            Op::Start(serde_json::from_value(input.clone()).map_err(|error| error.to_string())?)
        }
        "stop" => Op::Stop,
        "reconnect" => Op::Reconnect,
        "open" => Op::Open {
            account: text(input.get("account")),
            id: text(input.get("id")),
        },
        "move" => Op::Move(text(Some(input))),
        "action" => Op::Action(action(&text(Some(input)))?),
        "chat" => Op::Chat(text(Some(input))),
        other => return Err(unknown(other)),
    })
}

fn epoch(token: &Value) -> Result<ConnectionEpoch, String> {
    let number = token
        .get("epoch")
        .and_then(Value::as_number)
        .ok_or("a pending reply has no epoch")?;
    ConnectionEpoch::try_from(number.clone()).map_err(|error| error.to_string())
}

fn pending(token: &Value, never_current: RequestGeneration) -> Result<Pending, String> {
    let generation = match token.get("generation").and_then(Value::as_number) {
        Some(number) => {
            RequestGeneration::try_from(number.clone()).map_err(|error| error.to_string())?
        }
        None => never_current,
    };
    let generation_of_identified_request = |generation| match js::string(token.get("id")) {
        Some(_) => generation,
        None => never_current,
    };
    Ok(match js::string(token.get("op")).unwrap_or("") {
        "start" => Pending::Start {
            generation,
            correspondence: token
                .get("correspondence")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            previous: GamePhase::from_key(&text(token.get("previous"))).unwrap_or(GamePhase::Idle),
            left: token
                .get("left")
                .filter(|left| left.is_object())
                .map(|left| Left {
                    id: text(left.get("id")),
                    account: text(left.get("account")),
                }),
        },
        "stop" => Pending::Stop,
        "reconnect" => Pending::Reconnect { generation },
        "open" => Pending::Open {
            generation,
            account: text(token.get("account")),
            id: text(token.get("id")),
        },
        "move" => Pending::Move {
            generation: generation_of_identified_request(generation),
            id: text(token.get("id")),
            epoch: epoch(token)?,
            sent: token.get("sent").and_then(Value::as_f64).unwrap_or(0.0),
        },
        "action" => Pending::Action {
            generation: generation_of_identified_request(generation),
            id: text(token.get("id")),
            epoch: epoch(token)?,
            action: action(&text(token.get("action")))?,
        },
        "chat" => Pending::Chat {
            id: text(token.get("id")),
            heard: Default::default(),
        },
        other => return Err(unknown(other)),
    })
}
