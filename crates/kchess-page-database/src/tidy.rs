use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::{DatabaseId, PlayerName, PlayerNames};
use kchess_contracts::types::{DatabaseInfo, GameDbName, GameDbNameGroup};
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::direction::h_flex;
use kchess_ui::icon;
use kchess_ui::notice::Notice;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::space;
use kchess_ui::text;

use crate::core::AppCore;
use crate::game_db::GameDbHandle;
use crate::loading::{self, Loading};
use crate::theme::Palette;
use crate::widgets::{self, Pill};

pub(crate) fn remove_duplicates(info: DatabaseInfo, window: &mut Window, cx: &mut App) {
    let count = cx.global::<AppCore>().request(calls::build(|| {
        Ok(calls::GameDbDuplicates {
            database: DatabaseId::new(info.id.clone())?,
        })
    }));
    window
        .spawn(cx, async move |cx| {
            let count = count.await;
            cx.update(|window, cx| match count {
                Ok(0) => window.push_notice(Notice::info(text::database::NO_DUPLICATE_GAMES), cx),
                Ok(count) => ask_remove(info, count, window, cx),
                Err(cause) => kchess_ui_app::notifications::error(
                    Some(text::database::COULD_NOT_LOOK_FOR_DUPLICATES.as_str()),
                    loading::failure("database", &cause),
                    window,
                    cx,
                ),
            })
            .ok();
        })
        .detach();
}

fn ask_remove(info: DatabaseInfo, count: u64, window: &mut Window, cx: &mut App) {
    let title = text::database::remove(text::database::duplicates_count(text::Count::of(
        count as f64,
    )));
    let description = text::database::games_with_the_same_players_date(&info.name);
    widgets::confirm_danger(
        window,
        cx,
        title,
        description,
        text::database::REMOVE_2,
        move |_, cx| {
            let db = cx.global::<GameDbHandle>().0.clone();
            db.update(cx, |db, cx| db.remove_duplicates(info.id.clone(), cx));
        },
    );
}

pub(crate) fn merge_names(info: DatabaseInfo, window: &mut Window, cx: &mut App) {
    let dialog = cx.new(|cx| NamesDialog::new(info, cx));
    widgets::open_dialog(window, cx, move |dialog_box, _, _| {
        dialog_box
            .title(text::database::MERGE_PLAYER_NAMES_2)
            .w(DialogSize::Medium)
            .child(dialog.clone())
    });
}

struct SpellingsOfOnePlayer {
    names: Vec<GameDbName>,
    keep: usize,
}

impl SpellingsOfOnePlayer {
    fn kept_and_replaced(&self) -> (String, Vec<String>) {
        let kept = self.names[self.keep].name.clone();
        let gone = self
            .names
            .iter()
            .filter(|name| name.name != kept)
            .map(|name| name.name.clone())
            .collect();
        (kept, gone)
    }
}

pub(crate) struct NamesDialog {
    list_scroll: widgets::NestedScroll,
    database: String,
    groups: Vec<SpellingsOfOnePlayer>,
    loading: Loading,
    merging: bool,
    error: Option<kchess_contracts::said::Said>,
}

impl NamesDialog {
    fn new(info: DatabaseInfo, cx: &mut Context<Self>) -> Self {
        let mut dialog = NamesDialog {
            list_scroll: widgets::NestedScroll::new(),
            database: info.id,
            groups: Vec::new(),
            loading: Loading::default(),
            merging: false,
            error: None,
        };
        let groups = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::GameDbNameGroups {
                database: DatabaseId::new(dialog.database.clone())?,
            })
        }));
        dialog.loading.load(
            cx,
            "database",
            |dialog| &mut dialog.loading,
            groups,
            |dialog, answer: Result<Vec<GameDbNameGroup>, _>, _| {
                dialog.groups = answer
                    .unwrap_or_default()
                    .into_iter()
                    .map(|group| SpellingsOfOnePlayer {
                        names: group.names,
                        keep: 0,
                    })
                    .collect();
            },
        );
        dialog
    }

    fn merge(&mut self, which: Vec<usize>, window: &mut Window, cx: &mut Context<Self>) {
        if self.merging {
            return;
        }
        let merges: Vec<(String, Vec<String>)> = which
            .into_iter()
            .filter_map(|index| self.groups.get(index))
            .map(SpellingsOfOnePlayer::kept_and_replaced)
            .filter(|(_, gone)| !gone.is_empty())
            .collect();
        if merges.is_empty() {
            return;
        }
        self.merging = true;
        self.error = None;
        cx.notify();
        let core = cx.global::<AppCore>().clone();
        let database = self.database.clone();
        cx.spawn_in(window, async move |this, cx| {
            let mut failed = None;
            for (kept, gone) in merges {
                let merged = core
                    .request(calls::build(|| {
                        Ok(calls::GameDbMergeNames {
                            database: DatabaseId::new(database.clone())?,
                            into: PlayerName::new(kept.clone())?,
                            names: PlayerNames::new(gone)?,
                        })
                    }))
                    .await;
                if let Err(cause) = merged {
                    failed = Some(loading::failed("database", &cause));
                    break;
                }
                this.update(cx, |this, cx| {
                    this.groups
                        .retain(|group| group.names[group.keep].name != kept);
                    cx.notify();
                })
                .ok();
            }
            cx.update(|window, cx| {
                let db = cx.global::<GameDbHandle>().0.clone();
                db.update(cx, |db, cx| db.refresh(cx));
                let shown = this.update(cx, |this, cx| {
                    this.merging = false;
                    this.error = failed.clone();
                    cx.notify();
                });
                if shown.is_err()
                    && let Some(failed) = failed
                {
                    kchess_ui_app::notifications::error(
                        Some(text::database::COULD_NOT_MERGE_THE_PLAYER_NAMES.as_str()),
                        text::said(&failed),
                        window,
                        cx,
                    );
                }
            })
            .ok();
        })
        .detach();
    }

    fn render_group(
        &self,
        index: usize,
        group: &SpellingsOfOnePlayer,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> impl IntoElement + use<> {
        let pills = group
            .names
            .iter()
            .map(|name| Pill {
                icon: None,
                label: name.name.clone().into(),
                badge: Some(widgets::format_count(name.games as f64).into()),
                disabled: self.merging,
            })
            .collect();
        let page = cx.entity().downgrade();
        let choose = move |keep: usize, _: &mut Window, cx: &mut App| {
            page.update(cx, |this, cx| {
                if let Some(group) = this.groups.get_mut(index) {
                    group.keep = keep;
                    cx.notify();
                }
            })
            .ok();
        };
        let kept = group.names[group.keep].name.clone();
        h_flex()
            .id(("names-group", index))
            .gap(space::M)
            .py(space::S)
            .when(index > 0, |row| {
                row.border_t_1().border_color(palette.border)
            })
            .child(div().flex_1().min_w_0().child(widgets::wrapping_pills(
                "names-keep",
                pills,
                group.keep,
                choose,
                palette,
            )))
            .child(
                Button::new(("names-merge", index))
                    .outline()
                    .small()
                    .label(text::database::MERGE)
                    .accessibility_label(text::database::merge_into(&kept))
                    .disabled(self.merging)
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.merge(vec![index], window, cx)),
                    ),
            )
    }
}

impl Render for NamesDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let body = if self.loading.busy() {
            widgets::loading(text::database::FINDING_NAMES, &palette).into_any_element()
        } else if let Some(error) = self.loading.error() {
            div()
                .text_color(palette.error)
                .child(error.clone())
                .into_any_element()
        } else if self.groups.is_empty() {
            widgets::empty_state(
                icon("users"),
                text::database::NO_NAMES_TO_MERGE,
                text::database::EVERY_PLAYER_IN_THIS_DATABASE_IS,
                &palette,
            )
            .py(space::XL)
            .into_any_element()
        } else {
            let rows: Vec<AnyElement> = self
                .groups
                .iter()
                .enumerate()
                .map(|(index, group)| {
                    self.render_group(index, group, cx, &palette)
                        .into_any_element()
                })
                .collect();
            v_flex()
                .gap(space::S)
                .child(widgets::caption(
                    text::database::THE_CHOSEN_NAME_REPLACES_THE_OTHERS,
                    &palette,
                ))
                .child(
                    widgets::nested_scroll(
                        v_flex().id("names-groups").max_h(px(420.)),
                        &self.list_scroll,
                    )
                    .children(rows),
                )
                .into_any_element()
        };
        let all = self.groups.len();
        v_flex()
            .gap(space::M)
            .child(body)
            .child(widgets::dialog_footer(
                self.error
                    .as_ref()
                    .map(|error| ("names-error", text::said(error).into())),
                None,
                [
                    Button::new("names-done")
                        .ghost()
                        .label(text::database::DONE)
                        .on_click(|_, window, cx| window.close_dialog(cx))
                        .into_any_element(),
                    Button::new("names-merge-all")
                        .primary()
                        .icon(icon("users"))
                        .label(text::database::MERGE_ALL)
                        .loading(self.merging)
                        .disabled(self.merging || all < 2)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.merge((0..all).collect(), window, cx)
                        }))
                        .into_any_element(),
                ],
                &palette,
            ))
    }
}
