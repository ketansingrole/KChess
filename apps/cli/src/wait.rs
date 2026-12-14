use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use crate::core::Events;
use tokio::io::{AsyncBufReadExt, BufReader, Lines, Stdin};
use tokio::time::Interval;

use crate::core::{ClientEvent, CoreEvent};

pub enum Next {
    Event(CoreEvent),
    Line(String),
    Tick,
    Interrupted,
    Closed,
    InputEnded,
}

pub struct Wait<'a> {
    events: &'a mut Events,
    interrupt: Pin<Box<dyn Future<Output = std::io::Result<()>> + Send>>,
    interrupted: bool,
    lines: Option<Lines<BufReader<Stdin>>>,
    ticks: Option<Interval>,
}

impl<'a> Wait<'a> {
    pub fn new(events: &'a mut Events) -> Wait<'a> {
        Wait {
            events,
            interrupt: Box::pin(tokio::signal::ctrl_c()),
            interrupted: false,
            lines: None,
            ticks: None,
        }
    }

    pub fn typed(mut self) -> Self {
        self.lines = Some(BufReader::new(tokio::io::stdin()).lines());
        self
    }

    pub fn ticking(mut self, period: Duration) -> Self {
        self.ticks = Some(tokio::time::interval(period));
        self
    }

    pub async fn next(&mut self) -> Next {
        if self.interrupted {
            return Next::Interrupted;
        }
        let Wait {
            events,
            interrupt,
            interrupted,
            lines,
            ticks,
        } = self;
        let line = async {
            match lines {
                Some(lines) => lines.next_line().await,
                None => std::future::pending().await,
            }
        };
        let tick = async {
            match ticks {
                Some(ticks) => ticks.tick().await,
                None => std::future::pending().await,
            }
        };
        tokio::pin!(line, tick);
        loop {
            tokio::select! {
                _ = &mut *interrupt => {
                    *interrupted = true;
                    return Next::Interrupted;
                }
                event = events.recv() => match event {
                    None | Some(ClientEvent::Closed) => return Next::Closed,
                    Some(ClientEvent::Event(event)) => return Next::Event(event),
                    Some(ClientEvent::Reconnected) => continue,
                },
                _ = &mut tick => return Next::Tick,
                line = &mut line => return match line {
                    Ok(Some(line)) => Next::Line(line.trim().to_string()),
                    _ => Next::InputEnded,
                },
            }
        }
    }
}
