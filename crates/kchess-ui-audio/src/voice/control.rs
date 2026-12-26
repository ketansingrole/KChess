use gpui_kit::*;

use super::{State, VoiceEvent};

pub struct Control {
    pub owner: u64,
    pub enabled: bool,
    pub feedback: Option<SharedString>,
    pub heard: Option<SharedString>,
    push_to_talk_allowed: bool,
    waiting_to_start: bool,
}

pub struct BarSpec {
    pub id: &'static str,
    pub hint: &'static str,
    pub active: bool,
    pub grammar: Vec<String>,
}

impl Control {
    pub fn new(push: bool, cx: &mut App) -> Control {
        let owner = super::handle(cx).update(cx, |voice, _| voice.new_owner());
        Control {
            owner,
            enabled: false,
            feedback: None,
            heard: None,
            push_to_talk_allowed: push,
            waiting_to_start: false,
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn hear_clearly(&mut self, text: &str) -> VoiceEvent {
        self.enabled = true;
        VoiceEvent::Heard {
            owner: self.owner,
            heard: super::Heard::clear(text),
        }
    }

    pub fn owns(&self, event: &VoiceEvent) -> bool {
        match event {
            VoiceEvent::Heard { owner, .. } | VoiceEvent::Missed { owner, .. } => {
                *owner == self.owner
            }
        }
    }

    fn push_to_talk(&self, cx: &App) -> bool {
        self.push_to_talk_allowed && crate::settings::frontend(cx).voice_push_to_talk
    }

    pub fn toggle(&mut self, on: bool, grammar: Vec<String>, active: bool, cx: &mut App) {
        self.enabled = on;
        self.feedback = None;
        self.heard = None;
        let (owner, push) = (self.owner, self.push_to_talk(cx));
        super::handle(cx).update(cx, |voice, cx| {
            if on {
                voice.enable(owner, grammar, active, push, cx)
            } else {
                voice.disable(owner, cx)
            }
        });
    }

    pub fn sync(&mut self, grammar: Vec<String>, active: bool, cx: &mut App) {
        if !self.enabled {
            return;
        }
        let (owner, push) = (self.owner, self.push_to_talk(cx));
        super::handle(cx).update(cx, |voice, cx| {
            voice.update(owner, grammar, active, push, cx)
        });
    }

    pub(crate) fn is_on(&self, cx: &App) -> bool {
        self.enabled && super::handle(cx).read(cx).owner() == Some(self.owner)
    }

    pub(crate) fn ready(&self, cx: &App) -> Option<bool> {
        if !self.is_on(cx) {
            return None;
        }
        match super::handle(cx).read(cx).state {
            State::Paused | State::Listening => Some(true),
            State::Loading => Some(false),
            State::Off | State::Error => None,
        }
    }

    pub fn holds_start(&mut self, cx: &App) -> bool {
        self.enabled && !self.ready_now(cx)
    }

    pub fn ready_to_start(&mut self, cx: &App) -> bool {
        self.waiting_to_start && self.ready_now(cx)
    }

    pub fn waiting_to_start(&self) -> bool {
        self.waiting_to_start
    }

    pub fn stop_waiting_to_start(&mut self) {
        self.waiting_to_start = false;
    }

    fn ready_now(&mut self, cx: &App) -> bool {
        let ready = self.ready(cx);
        self.waiting_to_start = ready == Some(false);
        ready == Some(true)
    }

    pub fn bar<V: 'static>(
        &self,
        page: WeakEntity<V>,
        control: fn(&mut V) -> &mut Control,
        spec: BarSpec,
        cx: &App,
    ) -> AnyElement {
        let (bar, grammar) = self.spec(spec, true, cx);
        Self::draw(bar, grammar, page, control, cx)
    }

    pub fn board_bar<V: 'static>(
        &self,
        page: WeakEntity<V>,
        control: fn(&mut V) -> &mut Control,
        spec: BarSpec,
        cx: &App,
    ) -> (AnyElement, Option<AnyElement>) {
        let (bar, grammar) = self.spec(spec, false, cx);
        let line = super::bar::voice_line(&bar, cx);
        (Self::draw(bar, grammar, page, control, cx), line)
    }

    fn spec(&self, spec: BarSpec, inline: bool, cx: &App) -> (super::bar::Bar, Vec<String>) {
        let BarSpec {
            id,
            hint,
            active,
            grammar,
        } = spec;
        let bar = super::bar::Bar {
            id,
            owner: self.owner,
            enabled: self.is_on(cx),
            active,
            hint: hint.into(),
            feedback: self.feedback.clone(),
            heard: self.heard.clone(),
            extra: Vec::new(),
            inline,
        };
        (bar, grammar)
    }

    fn draw<V: 'static>(
        bar: super::bar::Bar,
        grammar: Vec<String>,
        page: WeakEntity<V>,
        control: fn(&mut V) -> &mut Control,
        cx: &App,
    ) -> AnyElement {
        let active = bar.active;
        super::voice_bar(
            bar,
            move |on, _, cx| {
                let grammar = grammar.clone();
                page.update(cx, |this, cx| {
                    control(this).toggle(on, grammar, active, cx);
                    cx.notify();
                })
                .ok();
            },
            cx,
        )
    }
}

#[derive(Default)]
pub struct DrillLog {
    last_miss: Option<(String, super::Entry)>,
}

impl DrillLog {
    pub fn log(&mut self, attempt: &super::Attempt, asked: &str, cx: &App) {
        let retry = self
            .last_miss
            .as_ref()
            .filter(|(question, _)| question == asked)
            .map(|(_, entry)| entry.clone());
        let entry = super::log(attempt, retry, cx);
        if !matches!(
            attempt.outcome,
            super::VoiceOutcome::Correct | super::VoiceOutcome::Played
        ) && let Some(entry) = entry
        {
            self.last_miss = Some((asked.to_string(), entry));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Control, State};

    #[gpui_kit::test]
    fn a_run_waits_for_the_voice_to_load_and_starts_once_it_listens(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            let _script = kchess_ui_app::scripted::start(cx);
            kchess_ui_app::settings::init_for_tests(cx);
            crate::voice::init(cx);
            let mut control = Control::new(false, cx);
            assert!(!control.holds_start(cx));
            assert!(!control.waiting_to_start());

            control.enabled = true;
            let owner = control.owner;
            let set = |state: State, cx: &mut gpui_kit::App| {
                crate::voice::handle(cx).update(cx, |voice, _| {
                    voice.owner = Some(owner);
                    voice.state = state;
                })
            };
            set(State::Loading, cx);
            assert!(control.holds_start(cx));
            assert!(control.waiting_to_start());
            assert!(!control.ready_to_start(cx));
            assert!(control.waiting_to_start());

            set(State::Listening, cx);
            assert!(control.ready_to_start(cx));
            assert!(!control.waiting_to_start());
            assert!(!control.ready_to_start(cx));
            assert!(!control.holds_start(cx));

            set(State::Loading, cx);
            assert!(control.holds_start(cx));
            control.stop_waiting_to_start();
            set(State::Listening, cx);
            assert!(!control.ready_to_start(cx));
        });
    }
}
