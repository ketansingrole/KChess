use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::{WindowExt as _, v_flex};
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::{DatabaseId, PlayerName};
use kchess_contracts::types::{GameDbStyle, GameDbTheme, GameDbTrait};
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui_data::game_db_list::theme_name;

use crate::DatabasePage;
use crate::core::AppCore;
use crate::loading::Loading;
use crate::report::score;
use crate::theme::{Palette, radii};
use crate::widgets::{self, KeyboardFocus as _, Pressable as _};

const FEWEST_GAMES_COMPARED: u64 = 10;
const COLUMN: f32 = 72.;

pub(crate) struct StyleReport {
    page: WeakEntity<DatabasePage>,
    database: String,
    name: String,
    style: Option<GameDbStyle>,
    loading: Loading,
}

fn over_usual(style: &GameDbStyle, found: &GameDbTrait) -> Option<String> {
    let enough = style.compared > 0 && found.record.games >= FEWEST_GAMES_COMPARED;
    enough.then(|| match (found.over_usual * 100.).round() as i64 {
        0 => "=".to_string(),
        points @ 1.. => format!("+{points}"),
        points => format!("−{}", points.unsigned_abs()),
    })
}

fn cell(text: Option<String>) -> Div {
    div()
        .w(px(COLUMN))
        .flex_none()
        .text_align_end()
        .children(text)
}

impl StyleReport {
    pub(crate) fn new(
        page: WeakEntity<DatabasePage>,
        database: String,
        name: String,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = StyleReport {
            page,
            database: database.clone(),
            name: name.clone(),
            style: None,
            loading: Loading::default(),
        };
        let request = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::GameDbStyle {
                database: DatabaseId::new(database)?,
                name: PlayerName::new(name)?,
            })
        }));
        this.loading.load(
            cx,
            "database",
            |this| &mut this.loading,
            request,
            |this, answer, _| this.style = answer.ok(),
        );
        this
    }

    fn show(&self, theme: GameDbTheme, window: &mut Window, cx: &mut App) {
        let (database, name) = (self.database.clone(), self.name.clone());
        window.close_dialog(cx);
        self.page
            .update(cx, |page, cx| {
                page.show_theme(database, name, theme, window, cx)
            })
            .ok();
    }

    fn row(
        index: usize,
        style: &GameDbStyle,
        found: &GameDbTrait,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> impl IntoElement + use<> {
        let theme = found.theme;
        let name = theme_name(theme);
        let percent = |share: f64| widgets::format_percent((share * 100.).round());
        let games = found.record.games;
        let scored = score(&found.record).map(|score| format!("{score}%"));
        let compared = style.compared > 0;
        h_flex()
            .id(("style-theme", index))
            .test_support()
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(text::database::show_their_games_with(
                name.text(),
                text::games_count(text::Count::of(games as f64)),
                scored.clone().unwrap_or_default(),
            ))
            .px(space::S)
            .py(space::S_NUDGE)
            .rounded(radii::BOX)
            .text_size(font::SMALL)
            .cursor_pointer()
            .pressable(palette)
            .on_click(cx.listener(move |this, _, window, cx| this.show(theme, window, cx)))
            .child(div().flex_1().min_w_0().truncate().child(name.text()))
            .child(cell(Some(widgets::format_count(games as f64))))
            .child(cell(Some(percent(
                games as f64 / style.games.max(1) as f64,
            ))))
            .children(
                compared
                    .then(|| cell(Some(percent(found.usual_share))).text_color(palette.text_muted)),
            )
            .child(cell(scored))
            .children(compared.then(|| cell(over_usual(style, found))))
    }
}

impl Render for StyleReport {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use kchess_ui::text::database::{
            PLAYING_STYLE, STYLE_GAMES, STYLE_OVER_USUAL, STYLE_SCORE, STYLE_SHARE, STYLE_USUAL,
        };
        let palette = *cx.global::<Palette>();
        let Some(style) = self.style.clone() else {
            return v_flex().children(self.loading.error().map(|error| {
                div()
                    .text_size(font::SMALL)
                    .text_color(palette.error)
                    .child(error.clone())
            }));
        };
        if style.traits.is_empty() {
            return v_flex();
        }
        let compared = style.compared > 0;
        let head = |label: text::Message| cell(Some(label.text().to_string()));
        let rows: Vec<AnyElement> = style
            .traits
            .iter()
            .enumerate()
            .map(|(index, found)| Self::row(index, &style, found, cx, &palette).into_any_element())
            .collect();
        v_flex()
            .gap(space::XXS)
            .child(widgets::heading(PLAYING_STYLE, &palette))
            .child(
                h_flex()
                    .px(space::S)
                    .text_size(font::CAPTION)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.text_muted)
                    .child(div().flex_1())
                    .child(head(STYLE_GAMES))
                    .child(head(STYLE_SHARE))
                    .children(compared.then(|| head(STYLE_USUAL)))
                    .child(head(STYLE_SCORE))
                    .children(compared.then(|| head(STYLE_OVER_USUAL))),
            )
            .children(rows)
    }
}
