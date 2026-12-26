use super::{AnalysisKey, AnalysisPage, KEYS};
use crate::prefs::ViewPreference;
use crate::voice::moves::{Action, Reply, Turn};
use gpui_kit::*;
use kchess_domain::variant::Setup;
use kchess_domain::voice::AnalysisCommand;
use kchess_ui::text;
use kchess_ui_nav::page::page_key;

impl AnalysisPage {
    pub(super) fn typed_move(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let position = self.position();
        if let Some(uci) = self.move_box.take(position.as_ref(), window, cx) {
            self.play(&uci, cx);
        }
    }

    pub(super) fn key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !crate::board::page_has_keys(&self.focus, window, cx) {
            return;
        }
        let modifiers = &event.keystroke.modifiers;
        if modifiers.shift && !modifiers.control && !modifiers.platform && !modifiers.alt {
            match event.keystroke.key.as_str() {
                "right" => self.enter_variation(cx),
                "left" => self.exit_variation(cx),
                "n" if self.step_errors(true, cx) => {}
                _ => return,
            }
            cx.stop_propagation();
            return;
        }
        if modifiers.modified() {
            return;
        }
        let key = event.keystroke.key.as_str();
        match key {
            "left" => self.back(cx),
            "right" => self.forward(cx),
            "up" | "home" => self.go_to_start(cx),
            "down" | "end" => self.go_to_end(cx),
            _ => match page_key(KEYS, key) {
                Some(AnalysisKey::Engine) => self.toggle_engine(cx),
                Some(AnalysisKey::Threat) => self.toggle_threat(cx),
                Some(AnalysisKey::Comment) => self.focus_notes(window, cx),
                Some(AnalysisKey::Explorer) => self.toggle_explorer(window, cx),
                Some(AnalysisKey::Delete) => self.delete_from_here(window, cx),
                Some(AnalysisKey::NextError) if self.step_errors(false, cx) => {}
                Some(AnalysisKey::Glyph) if !self.path.is_empty() => {
                    let nag = key.parse::<u32>().unwrap_or_default();
                    self.toggle_glyph(&self.path.clone(), nag, cx)
                }
                Some(AnalysisKey::Best) if !crate::settings::frontend(cx).voice_push_to_talk => {
                    self.play_best(cx)
                }
                _ => return,
            },
        }
        cx.stop_propagation();
    }

    fn voice_line(&self) -> Vec<String> {
        self.root
            .nodes_along(&self.path)
            .iter()
            .skip(1)
            .map(|node| node.san.clone())
            .collect()
    }

    pub(super) fn sync_voice(&mut self, cx: &mut Context<Self>) {
        let (context, line) = (self.path.clone(), self.voice_line());
        self.voice.sync(
            &context,
            Some(line),
            kchess_domain::voice::grammar(kchess_domain::voice::Grammar::Analysis).to_vec(),
            true,
            cx,
        );
    }

    pub(super) fn voice_heard(&mut self, event: &crate::voice::VoiceEvent, cx: &mut Context<Self>) {
        let setup = Setup {
            variant: self.root.variant(),
            fen: self.node().fen.clone(),
        };
        let best = (Self::assistance_allowed(cx)
            && !self.hides_engine()
            && self.threat_position().is_none())
        .then(|| self.lines(cx).first().cloned())
        .flatten()
        .and_then(|line| line.pv.first().cloned());
        let mut command: Option<AnalysisCommand> = None;
        let turn = Turn {
            taking: true,
            idle: None,
            immediate: true,
        };
        let Some(action) = self.voice.hear(
            event,
            &setup,
            turn,
            |text| {
                let said = kchess_domain::voice::analysis_command(text)?;
                let feedback = if said == AnalysisCommand::Best && best.is_none() {
                    text::analysis::THE_ENGINE_HAS_NO_MOVE_YET.to_string()
                } else {
                    format!("“{text}”")
                };
                command = Some(said);
                Some(Reply {
                    said: said.as_str().to_string(),
                    feedback,
                    understood: true,
                })
            },
            cx,
        ) else {
            return;
        };
        match (action, command) {
            (Action::Play(uci), _) => {
                self.play(&uci, cx);
            }
            (_, Some(AnalysisCommand::Back)) => self.back(cx),
            (_, Some(AnalysisCommand::Forward)) => self.forward(cx),
            (_, Some(AnalysisCommand::Start)) => self.go_to_start(cx),
            (_, Some(AnalysisCommand::End)) => self.go_to_end(cx),
            (_, Some(AnalysisCommand::Best)) => {
                if let Some(uci) = best {
                    self.play(&uci, cx);
                }
            }
            (_, Some(AnalysisCommand::Flip)) => self.flip(cx),
            (_, Some(AnalysisCommand::Engine)) => self.toggle_engine(cx),
            (_, None) => {}
        }
        cx.notify();
    }

    pub fn toggle_engine(&mut self, cx: &mut Context<Self>) {
        let on = !Self::engine_on(cx);
        crate::prefs::set(cx, ViewPreference::AnalysisEngine(Some(on)));
        self.engine_changed(cx);
    }
}
