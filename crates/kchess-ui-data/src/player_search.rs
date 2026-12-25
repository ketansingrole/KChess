use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::{FideQuery, Username};
use kchess_contracts::types::{FidePlayer, GameSite, PlayerSuggestion};
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;
use kchess_ui_app::log::ResultExt as _;
use kchess_ui_app::prefs::ViewPreference;

use crate::core::AppCore;
use crate::loading::Epoch;
use crate::theme::{Palette, radii};
use crate::widgets::{KeyboardFocus as _, Pressable as _};
use kchess_ui::theme::elevation::{Elevate as _, Elevation};

#[derive(Clone, Copy)]
pub struct OpenPlayer(pub fn(&str, &mut Window, &mut App));

impl Global for OpenPlayer {}

pub fn open_player(username: &str, window: &mut Window, cx: &mut App) {
    if let Some(OpenPlayer(open)) = cx.try_global::<OpenPlayer>().copied() {
        open(username, window, cx);
    }
}

pub fn player_link(id: impl Into<ElementId>, name: String, ring: Hsla) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Link)
        .keyboard_focus(ring)
        .aria_label(name.clone())
        .truncate()
        .cursor_pointer()
        .pressable_link()
        .child(name.clone())
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            open_player(&name, window, cx)
        })
}

pub fn site_label(site: GameSite) -> &'static str {
    match site {
        GameSite::Lichess => text::NAV_LICHESS.as_str(),
        GameSite::Chesscom => "Chess.com",
    }
}

fn keep_recent(site: GameSite, recent: Vec<String>) -> ViewPreference {
    match site {
        GameSite::Lichess => ViewPreference::PlayersRecent(Some(recent)),
        GameSite::Chesscom => ViewPreference::ChesscomPlayersRecent(Some(recent)),
    }
}
const RECENT_KEPT: usize = 8;
pub(crate) const SUGGESTED: usize = 12;
pub const SEARCH_WAIT: std::time::Duration = std::time::Duration::from_millis(250);

pub fn remember(site: GameSite, username: &str, cx: &mut App) {
    let mut recent = recent(site, cx);
    recent.retain(|name| !name.eq_ignore_ascii_case(username));
    recent.insert(0, username.to_string());
    recent.truncate(RECENT_KEPT);
    crate::prefs::set(cx, keep_recent(site, recent));
}

pub fn recent(site: GameSite, cx: &App) -> Vec<String> {
    let prefs = crate::prefs::get(cx);
    match site {
        GameSite::Lichess => prefs.players_recent.clone(),
        GameSite::Chesscom => prefs.chesscom_players_recent.clone(),
    }
    .unwrap_or_default()
}

pub fn clear_recent(site: GameSite, cx: &mut App) {
    crate::prefs::set(cx, keep_recent(site, Vec::new()));
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub pick: String,
    pub name: String,
    pub title: Option<String>,
    pub online: bool,
    pub detail: Option<String>,
}

impl Found {
    fn lichess(player: PlayerSuggestion) -> Found {
        Found {
            pick: player.username.clone(),
            name: player.username,
            title: player.title,
            online: player.online == Some(true),
            detail: None,
        }
    }

    fn fide(player: FidePlayer) -> Found {
        Found {
            pick: player.id.to_string(),
            detail: Some(fide_detail(&player)),
            name: player.name,
            title: player.title,
            online: false,
        }
    }
}

pub(crate) fn fide_detail(player: &FidePlayer) -> String {
    let rating =
        |rating: Option<u16>| rating.map_or("–".to_string(), |rating| rating.to_string());
    let mut parts = Vec::new();
    if !player.federation.is_empty() {
        parts.push(player.federation.clone());
    }
    parts.extend([player.standard, player.rapid, player.blitz].map(rating));
    parts.join(" · ")
}

pub enum NameField {
    Entered(Option<String>),
    Changed,
}

pub fn follow_name_field<V: 'static>(
    input: &Entity<InputState>,
    matches: fn(&mut V) -> &mut NameMatches,
    typed_counts: bool,
    window: &mut Window,
    cx: &mut Context<V>,
    handle: impl Fn(&mut V, NameField, &mut Window, &mut Context<V>) + 'static,
) -> Subscription {
    cx.subscribe_in(
        input,
        window,
        move |this, input, event: &InputEvent, window, cx| {
            let focused = input.read(cx).focus_handle(cx).is_focused(window);
            matches(this).follow(event, focused);
            match event {
                InputEvent::PressEnter { .. } => {
                    let typed = if typed_counts {
                        input.read(cx).value().to_string()
                    } else {
                        String::new()
                    };
                    let name = matches(this).entered(&typed);
                    handle(this, NameField::Entered(name), window, cx);
                }
                InputEvent::Change => handle(this, NameField::Changed, window, cx),
                _ => {}
            }
            cx.notify();
        },
    )
}

#[derive(Default)]
pub struct NameMatches {
    found: Vec<Found>,
    epoch: Epoch,
    open: bool,
    chosen: Option<(usize, String)>,
}

impl NameMatches {
    pub fn found(&self) -> &[Found] {
        &self.found
    }

    pub fn clear(&mut self) {
        self.forget();
        self.close();
    }

    pub fn forget(&mut self) {
        self.epoch.invalidate();
        self.found.clear();
        self.chosen = None;
    }

    pub(crate) fn close(&mut self) {
        self.open = false;
        self.chosen = None;
    }

    pub(crate) fn follow(&mut self, event: &InputEvent, focused: bool) {
        match event {
            InputEvent::Focus => self.open = true,
            InputEvent::Blur => self.close(),
            InputEvent::Change => {
                self.chosen = None;
                self.open = focused;
            }
            InputEvent::PressEnter { .. } => {}
        }
    }

    pub(crate) fn entered(&mut self, typed: &str) -> Option<String> {
        let chosen = self.chosen.take().map(|(_, name)| name);
        self.close();
        let typed = typed.trim();
        chosen.or_else(|| (!typed.is_empty()).then(|| typed.to_string()))
    }

    pub fn search<V: 'static>(
        &mut self,
        typed: &str,
        shown: Option<&str>,
        matches: fn(&mut V) -> &mut NameMatches,
        cx: &mut Context<V>,
    ) {
        let term = typed.trim().to_string();
        let asked = term.chars().count() >= 3
            && kchess_domain::links::is_username(&term)
            && !shown.is_some_and(|name| name.eq_ignore_ascii_case(&term));
        self.run(asked, matches, cx, async move |core| {
            let found = core.lookup(calls::build(|| {
                Ok(calls::SearchPlayers {
                    term: Username::new(term)?,
                })
            }));
            Some(
                found
                    .await
                    .warn_on_err()?
                    .into_iter()
                    .map(Found::lichess)
                    .collect(),
            )
        });
    }

    pub fn search_fide<V: 'static>(
        &mut self,
        typed: &str,
        matches: fn(&mut V) -> &mut NameMatches,
        cx: &mut Context<V>,
    ) {
        let query = typed.trim().to_string();
        let asked = query.chars().count() >= 3;
        self.run(asked, matches, cx, async move |core| {
            let found = core.lookup(calls::build(|| {
                Ok(calls::SearchFidePlayers {
                    query: FideQuery::new(query)?,
                })
            }));
            Some(
                found
                    .await
                    .warn_on_err()?
                    .into_iter()
                    .map(Found::fide)
                    .collect(),
            )
        });
    }

    fn run<V: 'static>(
        &mut self,
        asked: bool,
        matches: fn(&mut V) -> &mut NameMatches,
        cx: &mut Context<V>,
        ask: impl AsyncFnOnce(AppCore) -> Option<Vec<Found>> + 'static,
    ) {
        let epoch = self.epoch.start();
        if !asked || !crate::network::online(cx) {
            self.found.clear();
            cx.notify();
            return;
        }
        let core = cx.global::<AppCore>().clone();
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_WAIT).await;
            let current = this
                .update(cx, |owner, _| matches(owner).epoch.is_current(epoch))
                .unwrap_or(false);
            if !current {
                return;
            }
            let found = ask(core).await;
            this.update(cx, |owner, cx| {
                let matches = matches(owner);
                if !matches.epoch.is_current(epoch) {
                    return;
                }
                if let Some(mut found) = found {
                    found.truncate(SUGGESTED);
                    matches.found = found;
                }
                cx.notify();
            })
            .ok();
        });
        self.epoch.hold(task);
    }
}

pub struct NameGroup {
    pub label: &'static str,
    pub id: &'static str,
    pub names: Vec<String>,
    pub action: Option<AnyElement>,
}

impl NameGroup {
    pub fn new(label: &'static str, id: &'static str, names: Vec<String>) -> NameGroup {
        NameGroup {
            label,
            id,
            names,
            action: None,
        }
    }
}

fn once_each(groups: Vec<Vec<String>>, shown: Option<&str>) -> Vec<Vec<String>> {
    let mut seen: std::collections::HashSet<String> =
        shown.map(str::to_lowercase).into_iter().collect();
    let mut left = SUGGESTED;
    groups
        .into_iter()
        .map(|names| {
            let kept: Vec<String> = names
                .into_iter()
                .filter(|name| seen.insert(name.to_lowercase()))
                .take(left)
                .collect();
            left -= kept.len();
            kept
        })
        .collect()
}

pub struct NameSearch<'a> {
    pub id: &'static str,
    pub field: AnyElement,
    pub typed: &'a str,
    pub typed_hint: Option<&'static str>,
    pub known: Vec<NameGroup>,
    pub shown: Option<&'a str>,
}

struct NameRow {
    id: ElementId,
    pick: String,
    name: String,
    title: Option<String>,
    online: bool,
    detail: Option<String>,
    hint: Option<&'static str>,
}

pub fn name_search<V: 'static>(
    search: NameSearch<'_>,
    found: &NameMatches,
    matches: fn(&mut V) -> &mut NameMatches,
    pick: fn(&mut V, String, &mut Window, &mut Context<V>),
    palette: &Palette,
    cx: &mut Context<V>,
) -> Div {
    let NameSearch {
        id,
        field,
        typed,
        typed_hint,
        known,
        shown,
    } = search;
    let typed = typed.trim();
    let sections = name_sections(id, typed, typed_hint, known, shown, found);
    let names: Vec<String> = sections
        .iter()
        .flat_map(|(_, _, rows)| rows.iter().map(|row| row.pick.clone()))
        .collect();
    let typed_row_first = typed_hint.is_some()
        && sections
            .first()
            .is_some_and(|(label, _, _)| label.is_none());
    let chosen = found
        .chosen
        .as_ref()
        .map(|(at, _)| *at)
        .or(typed_row_first.then_some(0));
    let open = found.open && !names.is_empty();
    let keys = name_keys(names.clone(), chosen, matches, cx);
    let list = open.then(|| name_list(id, sections, chosen, matches, pick, palette, cx));
    div()
        .relative()
        .w_full()
        .on_key_down(keys)
        .child(field)
        .children(list)
}

type Section = (Option<&'static str>, Option<AnyElement>, Vec<NameRow>);

fn name_sections(
    id: &'static str,
    typed: &str,
    typed_hint: Option<&'static str>,
    known: Vec<NameGroup>,
    shown: Option<&str>,
    found: &NameMatches,
) -> Vec<Section> {
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    let mut sections: Vec<Section> = Vec::new();
    if let Some(hint) = typed_hint
        && kchess_domain::links::is_username(typed)
        && !shown.is_some_and(|shown| same(shown, typed))
        && !found.found.iter().any(|player| same(&player.name, typed))
    {
        sections.push((
            None,
            None,
            vec![NameRow {
                id: SharedString::from(format!("{id}-typed")).into(),
                pick: typed.to_string(),
                name: typed.to_string(),
                title: None,
                online: false,
                detail: None,
                hint: Some(hint),
            }],
        ));
    }
    if !found.found.is_empty() {
        let rows = found
            .found
            .iter()
            .enumerate()
            .map(|(index, player)| NameRow {
                id: (id, index).into(),
                pick: player.pick.clone(),
                name: player.name.clone(),
                title: player.title.clone(),
                online: player.online,
                detail: player.detail.clone(),
                hint: None,
            })
            .collect();
        sections.push((Some(text::PAGE_PLAYERS.as_str()), None, rows));
    } else {
        let typed_lower = typed.to_lowercase();
        let starts = |name: &String| name.to_lowercase().starts_with(&typed_lower);
        let names = once_each(
            known
                .iter()
                .map(|group| {
                    group
                        .names
                        .iter()
                        .filter(|name| starts(name))
                        .cloned()
                        .collect()
                })
                .collect(),
            shown,
        );
        for (group, names) in known.into_iter().zip(names) {
            if names.is_empty() {
                continue;
            }
            let rows = names
                .into_iter()
                .enumerate()
                .map(|(index, name)| NameRow {
                    id: (group.id, index).into(),
                    pick: name.clone(),
                    name,
                    title: None,
                    online: false,
                    detail: None,
                    hint: None,
                })
                .collect();
            sections.push((Some(group.label), group.action, rows));
        }
    }
    sections
}

fn name_keys<V: 'static>(
    names: Vec<String>,
    chosen: Option<usize>,
    matches: fn(&mut V) -> &mut NameMatches,
    cx: &mut Context<V>,
) -> impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static {
    cx.listener(move |owner: &mut V, event: &KeyDownEvent, _, cx| {
        let list = matches(owner);
        if !list.open || names.is_empty() {
            return;
        }
        let count = names.len();
        let at = list.chosen.as_ref().map(|(at, _)| *at).or(chosen);
        let next = match event.keystroke.key.as_str() {
            "down" => at.map_or(0, |at| (at + 1) % count),
            "up" => at.map_or(count - 1, |at| (at + count - 1) % count),
            "escape" => {
                list.close();
                cx.stop_propagation();
                cx.notify();
                return;
            }
            _ => return,
        };
        list.chosen = Some((next, names[next].clone()));
        cx.stop_propagation();
        cx.notify();
    })
}

fn name_list<V: 'static>(
    id: &'static str,
    sections: Vec<Section>,
    chosen: Option<usize>,
    matches: fn(&mut V) -> &mut NameMatches,
    pick: fn(&mut V, String, &mut Window, &mut Context<V>),
    palette: &Palette,
    cx: &mut Context<V>,
) -> impl IntoElement + use<V> {
    use gpui_kit::component::v_flex;
    use gpui_kit::prelude::FluentBuilder as _;
    use kchess_ui::direction::h_flex;
    let mut at = 0usize;
    let sections: Vec<AnyElement> = sections
        .into_iter()
        .enumerate()
        .map(|(number, (label, action, rows))| {
            let heading = label.map(|label| {
                h_flex()
                    .h(px(24.))
                    .px(space::S)
                    .justify_between()
                    .text_size(font::CAPTION)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.text_muted)
                    .child(label)
                    .children(action)
            });
            let rows: Vec<AnyElement> = rows
                .into_iter()
                .map(|row| {
                    let index = at;
                    at += 1;
                    let selected = chosen == Some(index);
                    name_row(row, index, selected, matches, pick, palette, cx)
                })
                .collect();
            v_flex()
                .py(space::XXS)
                .when(number > 0, |section| {
                    section.border_t_1().border_color(palette.border)
                })
                .children(heading)
                .children(rows)
                .into_any_element()
        })
        .collect();
    deferred(
        v_flex()
            .id(SharedString::from(format!("{id}-list")))
            .test_support()
            .role(Role::ListBox)
            .absolute()
            .top(relative(1.))
            .inset_start_0()
            .inset_end_0()
            .mt(space::XS)
            .max_h(px(336.))
            .overflow_y_scroll()
            .occlude()
            .p(space::XS)
            .rounded(radii::BOX)
            .border_1()
            .border_color(palette.border_accented)
            .bg(if palette.dark {
                palette.elevated
            } else {
                palette.bg
            })
            .elevate(Elevation::Raised, palette)
            .children(sections),
    )
    .with_priority(1)
}

fn name_row<V: 'static>(
    row: NameRow,
    index: usize,
    selected: bool,
    matches: fn(&mut V) -> &mut NameMatches,
    pick: fn(&mut V, String, &mut Window, &mut Context<V>),
    palette: &Palette,
    cx: &mut Context<V>,
) -> AnyElement {
    use gpui_kit::prelude::FluentBuilder as _;
    let (hover_name, pick_name) = (row.pick.clone(), row.pick.clone());
    let mut label = match &row.title {
        Some(title) => format!("{title} {}", row.name),
        None => row.name.clone(),
    };
    if let Some(detail) = &row.detail {
        label = format!("{label}, {detail}");
    }
    h_flex()
        .id(row.id)
        .test_support()
        .role(Role::ListBoxOption)
        .aria_label(match row.hint {
            Some(hint) => format!("{hint} {label}"),
            None if row.online => text::data::online(&label),
            None => label,
        })
        .aria_selected(selected)
        .h(px(32.))
        .px(space::S)
        .gap(space::S)
        .rounded(radii::BOX)
        .text_size(font::BODY)
        .cursor_pointer()
        .when(selected, |row| {
            row.bg(crate::theme::tint(
                palette.primary,
                kchess_ui::theme::Tint::Faint,
            ))
        })
        .on_mouse_move(cx.listener(move |owner: &mut V, _, _, cx| {
            let list = matches(owner);
            if list.chosen.as_ref().map(|(at, _)| *at) != Some(index) {
                list.chosen = Some((index, hover_name.clone()));
                cx.notify();
            }
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |owner: &mut V, _, window, cx| {
                cx.stop_propagation();
                matches(owner).close();
                pick(owner, pick_name.clone(), window, cx);
                cx.notify();
            }),
        )
        .when(row.hint.is_some(), |row| {
            row.child(
                kchess_ui::icon("search")
                    .size(icon_size::SMALL)
                    .flex_none()
                    .text_color(palette.text_muted),
            )
        })
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .gap(space::XS)
                .children(row.title.map(|title| {
                    div()
                        .flex_none()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.warning)
                        .child(title)
                }))
                .child(
                    div()
                        .truncate()
                        .text_color(palette.highlighted)
                        .child(row.name),
                )
                .when(row.online, |name| {
                    name.child(
                        div()
                            .size(px(6.))
                            .flex_none()
                            .rounded_full()
                            .bg(palette.success),
                    )
                }),
        )
        .children(row.detail.map(|detail| {
            div()
                .flex_none()
                .text_size(font::SMALL)
                .text_color(palette.text_muted)
                .font_features(crate::widgets::tabular())
                .child(detail)
        }))
        .children(row.hint.map(|hint| {
            div()
                .flex_none()
                .text_size(font::SMALL)
                .text_color(palette.text_muted)
                .child(hint)
        }))
        .into_any_element()
}

pub fn centred_search(search: impl IntoElement) -> Div {
    h_flex()
        .w_full()
        .gap(space::M)
        .child(div().flex_1().min_w_0())
        .child(
            div()
                .flex_auto()
                .max_w(px(480.))
                .min_w(px(240.))
                .child(search),
        )
        .child(div().flex_1().min_w_0())
}
