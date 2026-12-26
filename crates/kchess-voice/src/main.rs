#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]

mod vosk;

use std::io::{self, BufWriter, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use kchess_voice::LIBRARY;
use kchess_voice::protocol::{self, Answer, Request};

struct Args {
    model: PathBuf,
    library: PathBuf,
}

fn args() -> Result<Args, String> {
    let usage = || "usage: kchess-voice <model folder> [--library <libvosk>]".to_owned();
    let mut model = None;
    let mut library = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--library" {
            library = Some(PathBuf::from(args.next().ok_or_else(usage)?));
        } else if model.is_none() {
            model = Some(PathBuf::from(arg));
        } else {
            return Err(usage());
        }
    }
    let library = match library {
        Some(library) => library,
        None => std::env::current_exe()
            .map_err(|cause| format!("Could not locate the helper: {cause}"))?
            .with_file_name(LIBRARY),
    };
    Ok(Args {
        model: model.ok_or_else(usage)?,
        library,
    })
}

fn send(out: &mut impl Write, answer: &Answer) -> io::Result<()> {
    out.write_all(answer.line().as_bytes())?;
    out.flush()
}

fn serve(args: &Args, out: &mut impl Write) -> io::Result<ExitCode> {
    let vosk = match vosk::Vosk::load(&args.library) {
        Ok(vosk) => vosk,
        Err(message) => {
            send(out, &Answer::Error(message))?;
            return Ok(ExitCode::FAILURE);
        }
    };
    let model = match vosk.model(&args.model) {
        Ok(model) => model,
        Err(message) => {
            send(out, &Answer::Error(message))?;
            return Ok(ExitCode::FAILURE);
        }
    };
    send(out, &Answer::Ready(true))?;
    let mut recognizer = None;
    let mut input = io::stdin().lock();
    loop {
        let request = match protocol::read_request(&mut input) {
            Ok(Some(request)) => request,
            Ok(None) => return Ok(ExitCode::SUCCESS),
            Err(cause) => {
                send(out, &Answer::Error(cause.to_string()))?;
                return Ok(ExitCode::FAILURE);
            }
        };
        let answer = match request {
            Request::Grammar(grammar) => {
                recognizer = None;
                let phrases = serde_json::to_string(&grammar.grammar).unwrap_or_default();
                match model.recognizer(grammar.sample_rate, &phrases) {
                    Ok(created) => {
                        recognizer = Some(created);
                        Answer::Ok(true)
                    }
                    Err(message) => Answer::Error(message),
                }
            }
            Request::Audio(samples) => match recognizer.as_mut() {
                None => Answer::Error("No grammar was set.".into()),
                Some(recognizer) => match recognizer.accept(&samples) {
                    Ok(true) => protocol::result(&recognizer.result()),
                    Ok(false) => protocol::partial(&recognizer.partial()),
                    Err(message) => Answer::Error(message),
                },
            },
            Request::Final => match recognizer.as_mut() {
                None => Answer::Error("No grammar was set.".into()),
                Some(recognizer) => protocol::result(&recognizer.finish()),
            },
            Request::Invalid(message) => Answer::Error(message.into()),
        };
        send(out, &answer)?;
    }
}

fn main() -> ExitCode {
    let mut out = BufWriter::new(io::stdout().lock());
    let outcome = match args() {
        Ok(args) => serve(&args, &mut out),
        Err(message) => send(&mut out, &Answer::Error(message)).map(|()| ExitCode::FAILURE),
    };
    outcome.unwrap_or(ExitCode::FAILURE)
}
