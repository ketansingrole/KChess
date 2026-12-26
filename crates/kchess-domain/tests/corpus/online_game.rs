use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use kchess_domain::color;
use kchess_domain::js;
use kchess_domain::named::Named;
use kchess_domain::online_game::model::{Ctx, Model, Run};
use kchess_domain::online_game::server::ServerEvent;

use super::Out;

pub fn call(method: &str, args: &[Value]) -> Option<Out> {
    Some(match method {
        "onlineGameEvent" => step(args, 2, |model, ctx| {
            model.event(&ServerEvent::read(argument(args, 1)), ctx);
            Ok(())
        }),
        "onlineGameConnection" => step(args, 2, |model, ctx| {
            model.connection(&read(args, 1)?, ctx);
            Ok(())
        }),
        "onlineGameChecking" => step(args, 1, |model, ctx| {
            model.checking(ctx);
            Ok(())
        }),
        "onlineGameReset" => step(args, 1, |model, ctx| {
            Run::new(model, ctx).reset_game();
            Ok(())
        }),
        "onlineGameFinish" => step(args, 2, |model, ctx| {
            let input = argument(args, 1);
            let reason = js::to_string(input.get("reason"));
            let winner = js::string(input.get("winner")).and_then(color::from_name);
            Run::new(model, ctx).finish(winner, &Named::from(reason));
            Ok(())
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

fn step(
    args: &[Value],
    i: usize,
    body: impl FnOnce(&mut Model, &Ctx) -> Result<(), String>,
) -> Out {
    let mut model: Model = read(args, 0)?;
    let ctx: Ctx = read(args, i)?;
    body(&mut model, &ctx)?;
    Ok(json!({ "state": model }))
}
