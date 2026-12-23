use super::{Repertoire, train_study};
use crate::core::AppCore;
use crate::game::tree::TreePgn as _;
use crate::prefs::ViewPreference;
use crate::studies::StudyHandle;
use gpui_kit::*;
use kchess_contracts::types::StudyCommandFields;
use kchess_contracts::{Level, calls};
use kchess_ui::notice::PushNotice as _;
use kchess_ui::text;
use shakmaty::Color;

impl Repertoire {
    #[doc(hidden)]
    pub fn make_from_games(
        &mut self,
        database: String,
        name: Option<String>,
        color: Color,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let side = if color == Color::White {
            text::SIDE_WHITE
        } else {
            text::SIDE_BLACK
        };
        let made = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::GameDbRepertoireBuild {
                color: kchess_contracts::check::Side(color),
                database: kchess_contracts::check::DatabaseId::new(database)?,
            })
        }));
        let library = cx.global::<StudyHandle>().0.clone();
        self.making = true;
        cx.notify();
        // gpui-lints: allow(unguarded_answer) one build at a time: `making` hides the button until it ends
        cx.spawn_in(window, async move |this, cx| {
            let whose = name.clone().unwrap_or_else(|| "your".to_string());
            let built = match made.await {
                Ok(built) if built.moves > 0 => Ok(built),
                Ok(built) if built.games == 0 => {
                    Err(text::practice::none_of_games_as(&whose, side))
                }
                Ok(_) => Err(text::practice::too_few_of_games_as(&whose, side)),
                Err(cause) => {
                    crate::log::write(
                        Level::Warn,
                        "repertoire",
                        &format!("Making a repertoire from games failed: {cause}"),
                    );
                    Err(text::practice::COULD_NOT_MAKE_THE_REPERTOIRE.to_string())
                }
            };
            let saved = match built {
                Ok(built) => {
                    let title = match &name {
                        Some(name) => text::practice::as_2(name, side),
                        None => text::practice::your_games_as(side),
                    };
                    let save = this.update(cx, |_, cx| {
                        let library = library.read(cx);
                        library.command(StudyCommandFields::Save {
                            name: library.fresh_name(&title),
                            pgn: built.pgn,
                            id: None,
                            chapter_id: None,
                        })
                    });
                    match save {
                        Ok(save) => Some(save.await),
                        Err(_) => return,
                    }
                }
                Err(message) => {
                    this.update_in(cx, |this, window, cx| {
                        this.making = false;
                        window.push_notice(message, cx);
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            this.update_in(cx, |this, window, cx| {
                this.making = false;
                match saved {
                    Some(Ok(result)) => {
                        library.update(cx, |library, cx| {
                            library.apply(&result);
                            cx.notify();
                        });
                        if let Some(id) = result.id.clone() {
                            crate::prefs::set(
                                cx,
                                ViewPreference::RepertoireColor(Some(color.into())),
                            );
                            train_study(id, window, cx);
                        }
                        window.push_notice(text::practice::SAVED_TO_STUDIES, cx);
                    }
                    Some(Err(cause)) => {
                        crate::log::write(
                            Level::Warn,
                            "repertoire",
                            &format!("Saving the repertoire made from games failed: {cause}"),
                        );
                        window.push_notice(text::practice::COULD_NOT_SAVE_THE_STUDY, cx);
                    }
                    None => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn save_opening(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(mut tree), Some(opening)) = (self.drill.clone(), Self::opening(cx)) else {
            return;
        };
        tree.headers = None;
        tree.set_header("Event", &opening.name);
        let library = cx.global::<StudyHandle>().0.clone();
        let name = library.read(cx).fresh_name(&opening.name);
        self.saving = true;
        cx.notify();
        let saved = library.read(cx).command(StudyCommandFields::Save {
            name,
            pgn: tree.pgn_text(),
            id: None,
            chapter_id: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let saved = saved.await;
            this.update_in(cx, |this, window, cx| {
                this.saving = false;
                match saved {
                    Ok(result) => {
                        library.update(cx, |library, cx| {
                            library.apply(&result);
                            cx.notify();
                        });
                        window.push_notice(text::practice::SAVED_TO_STUDIES, cx);
                    }
                    Err(cause) => {
                        crate::log::write(
                            Level::Warn,
                            "opening-trainer",
                            &format!("Saving the opening failed: {cause}"),
                        );
                        window.push_notice(text::practice::COULD_NOT_SAVE_THE_STUDY, cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
