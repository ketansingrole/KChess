use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::said::Said;
use kchess_contracts::types::{Account, AccountStorage, Keyed, UsageCell, UsageReport};
use kchess_ui::direction::h_flex;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

use super::SettingsPage;
use crate::core::AppCore;
use crate::theme::Palette;
use crate::widgets::{self, Look, format_bytes, format_count};
use kchess_ui::icon;

const DELETE_ALL_DATA: kchess_ui::text::Message = text::settings::THIS_SIGNS_YOUR_ACCOUNTS_OUT_ON;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DataRow {
    pub label: String,
    pub badge: Option<&'static str>,
    pub detail: Option<&'static str>,
    pub stored: f64,
    pub games: f64,
    pub downloaded: f64,
    pub requests: f64,
}

pub(crate) fn data_rows(
    accounts: &[Account],
    usage: &UsageReport,
    storage: &Keyed<AccountStorage>,
) -> Vec<DataRow> {
    let known = |name: &str| {
        accounts
            .iter()
            .find(|account| account.username.to_lowercase() == name)
    };
    let mut names: Vec<String> = accounts
        .iter()
        .map(|account| account.username.to_lowercase())
        .collect();
    let counted = usage.accounts.iter().map(|(name, _)| name);
    for name in counted.chain(storage.iter().map(|(name, _)| name)) {
        if !names.iter().any(|known| known == name) {
            names.push(name.to_string());
        }
    }
    let mut rows: Vec<(bool, DataRow)> = names
        .into_iter()
        .map(|name| {
            let account = known(&name);
            let used = usage
                .accounts
                .get(&name)
                .map(|used| used.total)
                .unwrap_or_default();
            let kept = storage.get(&name).copied().unwrap_or_default();
            let label = if name.is_empty() {
                text::settings::APP_NO_ACCOUNT.to_string()
            } else {
                format!(
                    "@{}",
                    account
                        .map(|account| account.username.as_str())
                        .unwrap_or(&name)
                )
            };
            let badge = match account {
                Some(account) if account.connected => Some(text::settings::CONNECTED),
                Some(_) => Some(text::settings::FRIEND),
                None if !name.is_empty() => Some(text::settings::REMOVED),
                None => None,
            };
            (
                account.is_some(),
                DataRow {
                    label,
                    badge: badge.map(kchess_ui::text::Message::as_str),
                    detail: name
                        .is_empty()
                        .then_some(text::settings::SIGN_IN_AND_OTHER_REQUESTS_NOT.as_str()),
                    stored: (kept.bytes + kept.cache_bytes) as f64,
                    games: kept.games as f64,
                    downloaded: used.bytes_in as f64,
                    requests: used.requests as f64,
                },
            )
        })
        .filter(|(known, row)| {
            *known || row.stored > 0. || row.downloaded > 0. || row.requests > 0.
        })
        .collect();
    rows.sort_by(|(_, a), (_, b)| (b.downloaded + b.stored).total_cmp(&(a.downloaded + a.stored)));
    rows.into_iter().map(|(_, row)| row).collect()
}

fn total(usage: &UsageReport, field: fn(&UsageCell) -> i64) -> f64 {
    usage
        .accounts
        .iter()
        .map(|(_, used)| field(&used.total) as f64)
        .sum()
}

fn muted(text: String, palette: &Palette) -> Div {
    widgets::caption(text, palette)
}

fn head(text: &'static str, palette: &Palette) -> AnyElement {
    muted(text.into(), palette).into_any_element()
}

fn number_cell(child: AnyElement) -> Div {
    v_flex()
        .w(px(130.))
        .flex_shrink_0()
        .items_end()
        .child(child)
}

fn table_row(account: AnyElement, cells: [AnyElement; 3], palette: &Palette) -> Div {
    let [kept, down, count] = cells;
    h_flex()
        .gap(space::M)
        .py(space::S)
        .border_b_1()
        .border_color(palette.border)
        .text_size(font::BODY)
        .child(div().flex_1().min_w_0().child(account))
        .child(number_cell(kept))
        .child(number_cell(down))
        .child(number_cell(count))
}

fn usage_table(rows: Vec<DataRow>, storage_known: bool, palette: &Palette) -> Div {
    v_flex()
        .child(table_row(
            head(text::settings::ACCOUNT.as_str(), palette),
            [
                head(text::settings::STORED_HERE.as_str(), palette),
                head(text::settings::DOWNLOADED.as_str(), palette),
                head(text::settings::REQUESTS.as_str(), palette),
            ],
            palette,
        ))
        .children(rows.into_iter().map(|row| {
            table_row(
                v_flex()
                    .child(
                        h_flex()
                            .gap(space::S)
                            .child(div().font_weight(FontWeight::MEDIUM).child(row.label))
                            .children(
                                row.badge
                                    .map(|badge| widgets::badge(badge, Look::NeutralSoft, palette)),
                            ),
                    )
                    .children(row.detail.map(|detail| muted(detail.into(), palette)))
                    .into_any_element(),
                [
                    if storage_known {
                        v_flex()
                            .items_end()
                            .child(format_bytes(row.stored))
                            .child(muted(
                                text::games_count(text::Count::of(row.games)),
                                palette,
                            ))
                            .into_any_element()
                    } else {
                        muted(text::settings::LOADING.into(), palette).into_any_element()
                    },
                    div().child(format_bytes(row.downloaded)).into_any_element(),
                    div().child(format_count(row.requests)).into_any_element(),
                ],
                palette,
            )
        }))
}

impl SettingsPage {
    fn ask_reset_usage(window: &mut Window, cx: &mut App) {
        crate::widgets::confirm(
            window,
            cx,
            ButtonVariant::Primary,
            text::settings::RESET_THE_DATA_COUNTERS,
            text::settings::THIS_ONLY_CLEARS_THE_DOWNLOAD_COUNTS,
            (text::settings::RESET, text::CANCEL),
            |_, cx| {
                let reset = cx.global::<AppCore>().request(calls::ResetUsage {});
                cx.spawn(async move |cx| {
                    if let Err(cause) = reset.await {
                        crate::log::write(
                            kchess_contracts::Level::Warn,
                            "usage",
                            &format!("Resetting usage failed: {}", cause.message),
                        );
                    }
                    cx.update(|cx| {
                        kchess_ui_app::accounts::handle(cx)
                            .update(cx, |accounts, cx| accounts.refresh(cx))
                    });
                })
                .detach();
            },
        );
    }

    fn ask_clear_runs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        crate::widgets::confirm_danger(
            window,
            cx,
            text::settings::CLEAR_YOUR_LOCAL_SCORES,
            text::settings::THIS_DELETES_THE_STORM_STREAK_RUSH,
            text::settings::CLEAR,
            move |_, cx| {
                this.update(cx, |this, cx| this.clear_runs(cx)).ok();
            },
        );
    }

    fn ask_delete_all_data(window: &mut Window, cx: &mut App) {
        crate::widgets::confirm_danger(
            window,
            cx,
            text::settings::DELETE_ALL_OF_KCHESSS_DATA,
            DELETE_ALL_DATA,
            text::settings::DELETE_ALL_DATA,
            Self::delete_all_data,
        );
    }

    fn delete_all_data(window: &mut Window, cx: &mut App) {
        let deleting = cx.global::<AppCore>().request(calls::DeleteAllData {});
        window
            .spawn(cx, async move |cx| {
                let deleted = deleting.await;
                cx.update(|window, cx| match deleted {
                    Ok(()) => {
                        window.push_notice(
                            kchess_ui::notice::Notice::warning(
                                text::settings::KCHESS_QUITS_NOW_TO_FINISH_DELETING,
                            )
                            .title(text::settings::DATA_DELETED),
                            cx,
                        );
                        crate::host::quit(cx);
                    }
                    Err(cause) => kchess_ui_app::notifications::error(
                        Some(text::settings::COULD_NOT_DELETE_ALL_DATA.as_str()),
                        crate::loading::failure("privacy", &cause),
                        window,
                        cx,
                    ),
                })
                .ok();
            })
            .detach();
    }

    fn clear_runs(&mut self, cx: &mut Context<Self>) {
        self.runs_note = None;
        let clearing = cx
            .global::<AppCore>()
            .request(calls::ClearRuns { kind: None });
        // gpui-lints: allow(unguarded_answer) every answer writes the same note: an earlier one cannot hide a later one
        cx.spawn(async move |this, cx| {
            let cleared = clearing.await;
            this.update(cx, |this, cx| {
                this.runs_note = Some(match cleared {
                    Ok(_) => text::settings::LOCAL_SCORES_AND_PROGRESS_CLEARED.into(),
                    Err(cause) => {
                        crate::log::write(
                            kchess_contracts::Level::Warn,
                            "settings",
                            &format!("Clearing local scores failed: {}", cause.message),
                        );
                        cause.said
                    }
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn export_diagnostics(&mut self, cx: &mut Context<Self>) {
        self.exports.exporting = true;
        self.exports.diagnostics_note = None;
        let version = crate::host::version(cx);
        let composing = cx.background_spawn(async move { crate::log::diagnostics(&version, None) });
        let chosen = crate::export::choose_new_path(&crate::log::diagnostics_file_name(), cx);
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let saved = match chosen.await {
                Some(Ok(path)) => {
                    let text = composing.await;
                    Some(crate::export::write_file(&executor, path, text.into_bytes()).await)
                }
                other => other,
            };
            this.update(cx, |this, cx| {
                this.exports.exporting = false;
                this.exports.diagnostics_note = match saved {
                    Some(Ok(_)) => Some(text::settings::DIAGNOSTICS_EXPORTED.into()),
                    Some(Err(cause)) => {
                        crate::log::write(
                            kchess_contracts::Level::Warn,
                            "settings",
                            &format!("Diagnostics export failed: {cause}"),
                        );
                        Some(Said::data(cause))
                    }
                    None => None,
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn back_up_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = format!("kchess-settings-{}.json", crate::dates::today_iso());
        let chosen = crate::export::choose_new_path(&name, cx);
        let flushed = kchess_ui_app::settings::flush(cx);
        self.exports.backup_task = Some(cx.spawn_in(window, async move |this, cx| {
            let path = match chosen.await {
                Some(Ok(path)) => path,
                Some(Err(cause)) => {
                    this.update(cx, |this, cx| this.backed_up(Err(Said::data(cause)), cx))
                        .ok();
                    return;
                }
                None => return,
            };
            if let Err(cause) = flushed.await {
                this.update(cx, |this, cx| this.backed_up(Err(Said::data(cause)), cx))
                    .ok();
                return;
            }
            let Ok(export) = this.update(cx, |_, cx| {
                cx.global::<AppCore>().request(calls::build(|| {
                    Ok(calls::SettingsExport {
                        path: kchess_contracts::check::SettingsFilePath::new(
                            path.to_string_lossy().into_owned(),
                        )?,
                    })
                }))
            }) else {
                return;
            };
            let outcome = export
                .await
                .map(|()| path)
                .map_err(|cause| crate::loading::failed("settings", &cause));
            this.update_in(cx, |this, window, cx| match outcome {
                Ok(path) => {
                    this.exports.backup_note = None;
                    window.push_notice(
                        crate::export::saved_notice(text::settings::SETTINGS_BACKED_UP, path),
                        cx,
                    );
                    cx.notify();
                }
                Err(cause) => this.backed_up(Err(cause), cx),
            })
            .ok();
        }));
    }

    fn backed_up(&mut self, outcome: Result<(), Said>, cx: &mut Context<Self>) {
        self.exports.backup_note = outcome.err();
        cx.notify();
    }

    fn restore_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(text::settings::RESTORE.into()),
        });
        self.exports.backup_task = Some(cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(path) = paths
                .first()
                .map(|path| path.to_string_lossy().into_owned())
            else {
                return;
            };
            let Ok(import) = this.update(cx, |_, cx| {
                cx.global::<AppCore>().request(calls::build(|| {
                    Ok(calls::SettingsImport {
                        path: kchess_contracts::check::SettingsFilePath::new(path)?,
                    })
                }))
            }) else {
                return;
            };
            let outcome = import.await;
            this.update_in(cx, |this, window, cx| match outcome {
                Ok(_) => {
                    this.exports.backup_note = None;
                    let handle = cx
                        .global::<kchess_ui_app::settings::SettingsHandle>()
                        .0
                        .clone();
                    kchess_ui_app::settings::reload(&handle, cx);
                    window.push_notice(text::settings::SETTINGS_RESTORED, cx);
                    cx.notify();
                }
                Err(cause) => this.backed_up(Err(crate::loading::failed("settings", &cause)), cx),
            })
            .ok();
        }));
    }

    pub(super) fn accounts_card(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let (rows, usage, storage_known) = {
            let accounts = kchess_ui_app::accounts::handle(cx);
            let accounts = accounts.read(cx);
            (
                data_rows(
                    accounts.all(),
                    &accounts.usage,
                    accounts.storage().unwrap_or(&Keyed::default()),
                ),
                accounts.usage.clone(),
                accounts.storage().is_some(),
            )
        };
        let downloaded = total(&usage, |used| used.bytes_in);
        let requests = total(&usage, |used| used.requests);
        let since = usage
            .since
            .map(|at| {
                let day = crate::dates::local_format(at, kchess_ui::locale::Form::NumericDate);
                text::settings::since(&day)
            })
            .unwrap_or_default();
        let downloads = text::settings::downloaded_from_lichess(
            format_bytes(downloaded),
            text::settings::requests_count(text::Count::of(requests)),
            &since,
        );
        widgets::card(palette)
            .gap(space::L)
            .child(
                h_flex()
                    .justify_between()
                    .gap(space::M)
                    .child(
                        v_flex()
                            .gap(space::XXS)
                            .child(widgets::heading(text::settings::ACCOUNTS, palette))
                            .child(
                                div()
                                    .id("storage-downloaded")
                                    .test_support()
                                    .aria_label(downloads.clone())
                                    .child(muted(downloads, palette)),
                            ),
                    )
                    .child(
                        Button::new("data-reset-usage")
                            .outline()
                            .icon(icon("rotate-ccw"))
                            .label(text::settings::RESET_COUNTERS)
                            .disabled(requests == 0.)
                            .on_click(|_, window, cx| Self::ask_reset_usage(window, cx)),
                    ),
            )
            .map(|card| {
                if rows.is_empty() && !storage_known {
                    return card.child(widgets::loading_rows(
                        "storage-accounts-loading",
                        text::settings::LOADING,
                        2,
                        palette,
                    ));
                }
                if rows.is_empty() {
                    return card.child(widgets::empty_state(
                        icon("database"),
                        text::settings::NOTHING_COUNTED_YET,
                        text::settings::EACH_REQUEST_KCHESS_SENDS_TO_LICHESS,
                        palette,
                    ));
                }
                card.child(usage_table(rows, storage_known, palette))
            })
    }

    pub(super) fn scores_card(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        self.rows()
            .row(
                text::settings::LOCAL_SCORES,
                self.runs_note.as_ref().map(|note| text::said(note).into()),
                h_flex().child(
                    Button::new("data-clear-runs")
                        .outline()
                        .icon(icon("eraser"))
                        .label(text::settings::CLEAR_LOCAL_SCORES)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.ask_clear_runs(window, cx)),
                        ),
                ),
                None,
                palette,
            )
            .row(
                text::settings::SETTINGS_BACKUP,
                self.exports
                    .backup_note
                    .as_ref()
                    .map(|note| text::said(note).into()),
                h_flex()
                    .gap(space::S)
                    .child(
                        Button::new("data-back-up-settings")
                            .outline()
                            .icon(icon("download"))
                            .label(text::settings::BACK_UP_SETTINGS)
                            .on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.back_up_settings(window, cx)
                                }),
                            ),
                    )
                    .child(
                        Button::new("data-restore-settings")
                            .outline()
                            .icon(icon("upload"))
                            .label(text::settings::RESTORE_SETTINGS)
                            .on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.restore_settings(window, cx)
                                }),
                            ),
                    ),
                None,
                palette,
            )
            .row(
                text::settings::DELETE_ALL_DATA,
                Some(text::settings::SIGNS_OUT_OF_LICHESS_AND_CHATGPT.into()),
                h_flex().child(
                    Button::new("data-delete-all")
                        .outline()
                        .danger()
                        .icon(icon("trash-2"))
                        .label(text::settings::DELETE_ALL_DATA)
                        .on_click(|_, window, cx| Self::ask_delete_all_data(window, cx)),
                ),
                None,
                palette,
            )
            .row(
                text::settings::DIAGNOSTICS,
                Some(self.exports.diagnostics_note.as_ref().map_or_else(
                    || text::settings::EXPORTS_LOGS_WITHOUT_TOKENS_GAMES_OR.into(),
                    |note| text::said(note).into(),
                )),
                h_flex().child(
                    Button::new("data-diagnostics")
                        .outline()
                        .icon(icon("download"))
                        .label(text::settings::EXPORT_DIAGNOSTICS)
                        .loading(self.exports.exporting)
                        .on_click(cx.listener(|this, _, _, cx| this.export_diagnostics(cx))),
                ),
                None,
                palette,
            )
            .card(palette)
    }
}

#[derive(Default)]
pub(crate) struct Exports {
    pub(crate) diagnostics_note: Option<Said>,
    pub(crate) backup_note: Option<Said>,
    backup_task: Option<Task<()>>,
    exporting: bool,
}
