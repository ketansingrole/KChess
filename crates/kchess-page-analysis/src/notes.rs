use crate::prefs::ViewPreference;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{Selectable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_domain::training::clock::format_clock;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;

use super::AnalysisPage;
use crate::board::Drawn;
use kchess_domain::trainer::analysis_tree;
use kchess_domain::trainer::symbols;
use kchess_ui::icon;

use crate::game::tree::{comment_text, move_number};
use crate::theme::{Palette, Tint, radii, tint};
use crate::widgets::KeyboardFocus as _;
use crate::widgets::Pressable as _;

pub(crate) fn move_glyphs() -> impl Iterator<Item = (i64, &'static str, SharedString)> {
    analysis_tree::MOVE_GLYPHS.into_iter().map(|glyph| {
        (
            glyph.nag as i64,
            glyph.glyph,
            SharedString::from(text::said(&glyph.label)),
        )
    })
}

pub(crate) fn symbol_items(
    menu: PopupMenu,
    page: &WeakEntity<AnalysisPage>,
    path: &str,
    nags: &[u32],
    white_moved: bool,
) -> PopupMenu {
    let (positions, remarks): (Vec<_>, Vec<_>) =
        symbols::symbols(white_moved).partition(symbols::Symbol::is_position);
    [positions, remarks].into_iter().fold(menu, |menu, group| {
        group.into_iter().fold(menu.separator(), |menu, symbol| {
            let (page, path) = (page.clone(), path.to_string());
            menu.item(
                PopupMenuItem::new(format!("{}  {}", symbol.sign, text::said(&symbol.label)))
                    .checked(symbols::has_symbol(nags, symbol.nag))
                    .on_click(move |_, _, cx| {
                        page.update(cx, |page, cx| page.toggle_symbol(&path, symbol.nag, cx))
                            .ok();
                    }),
            )
        })
    })
}

pub(super) fn with_glyph(nags: Option<&[u32]>, nag: Option<i64>) -> Option<Vec<u32>> {
    let nags: Vec<f64> = nags
        .unwrap_or_default()
        .iter()
        .map(|&n| f64::from(n))
        .collect();
    let nags = analysis_tree::set_move_glyph(&nags, nag.map(|n| n as f64))?;
    Some(nags.into_iter().map(|n| n as u32).collect())
}

pub(crate) struct Notes {
    pub field: Entity<TextareaState>,
    pub editing: bool,
    pub filled_for: Option<String>,
}

impl AnalysisPage {
    fn raw_comment(&self) -> String {
        self.node()
            .comments
            .clone()
            .unwrap_or_default()
            .join("\n\n")
    }

    pub(super) fn shown_comment(&self) -> String {
        self.node()
            .comments
            .iter()
            .flatten()
            .map(|comment| comment_text(comment))
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    pub(super) fn sync_notes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.notes.filled_for.as_deref() == Some(self.path.as_str()) {
            return;
        }
        self.notes.filled_for = Some(self.path.clone());
        self.notes.editing = false;
        let shown = self.shown_comment();
        self.notes
            .field
            .update(cx, |field, cx| field.set_value(shown, window, cx));
    }

    pub(super) fn write_comment(&mut self, cx: &mut Context<Self>) {
        let typed = self.notes.field.read(cx).value().to_string();
        if typed == self.shown_comment() {
            return;
        }
        let next = analysis_tree::with_comment_text(&self.raw_comment(), &typed);
        let path = self.path.clone();
        self.root.node_at_mut(&path).comments = (!next.is_empty()).then(|| vec![next]);
        self.typing_comment = Some(path);
        self.changed(cx);
    }

    pub(super) fn drawn_on_node(&self) -> Vec<Drawn> {
        analysis_tree::comment_shapes(self.node().comments.as_deref().unwrap_or_default())
            .iter()
            .filter_map(Drawn::of_shape)
            .collect()
    }

    pub(super) fn save_drawn(&mut self, drawn: &[Drawn], cx: &mut Context<Self>) {
        if drawn == self.drawn_on_node() {
            return;
        }
        let shapes: Vec<_> = drawn.iter().map(Drawn::shape).collect();
        let next = analysis_tree::with_comment_shapes(&self.raw_comment(), &shapes);
        let path = self.path.clone();
        self.root.node_at_mut(&path).comments = (!next.is_empty()).then(|| vec![next]);
        self.changed(cx);
    }

    pub(super) fn focus_notes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::prefs::set(
            cx,
            ViewPreference::AnalysisTool(Some(kchess_contracts::types::AnalysisTool::Moves)),
        );
        self.notes.editing = true;
        self.notes
            .field
            .update(cx, |field, cx| field.focus(window, cx));
        cx.notify();
    }

    pub(super) fn toggle_glyph(&mut self, path: &str, nag: i64, cx: &mut Context<Self>) {
        let chosen = (self.glyph_of(path) != Some(nag)).then_some(nag);
        let node = self.root.node_at_mut(path);
        node.nags = with_glyph(node.nags.as_deref(), chosen);
        self.changed(cx);
    }

    pub(super) fn toggle_symbol(&mut self, path: &str, nag: u32, cx: &mut Context<Self>) {
        let node = self.root.node_at_mut(path);
        let nags = symbols::toggled(node.nags.as_deref().unwrap_or_default(), nag);
        node.nags = (!nags.is_empty()).then_some(nags);
        self.changed(cx);
    }

    pub(super) fn glyph_of(&self, path: &str) -> Option<i64> {
        self.root
            .node_at(path)
            .nags
            .iter()
            .flatten()
            .copied()
            .find(|nag| (1..=6).contains(nag))
            .map(i64::from)
    }

    pub(super) fn render_notes(&self, cx: &mut Context<Self>, palette: &Palette) -> AnyElement {
        let node = self.node();
        let subject = if self.path.is_empty() {
            text::analysis::THE_STARTING_POSITION.to_string()
        } else {
            format!(
                "{} {}",
                move_number(node.ply.saturating_sub(1), true),
                node.san
            )
        };
        let clock = kchess_domain::position::comment_clock(&self.raw_comment())
            .map(|seconds| format_clock(seconds * 1000.));
        let current = self.glyph_of(&self.path);
        let open = self.notes.editing || !self.shown_comment().is_empty();
        let glyphs = (!self.path.is_empty()).then(|| {
            h_flex()
                .gap(space::XXS)
                .children(move_glyphs().map(|(nag, glyph, label)| {
                    self.glyph_button((nag, glyph, label), current == Some(nag), palette, cx)
                }))
                .child(self.symbols_button(cx))
        });
        let head = h_flex()
            .gap(space::S)
            .min_h(px(28.))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .text_size(font::SMALL)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.text_muted)
                    .child(div().truncate().child(if self.path.is_empty() {
                        text::analysis::STARTING_POSITION.to_string()
                    } else {
                        subject.clone()
                    }))
                    .children(clock.filter(|clock| !clock.is_empty()).map(|clock| {
                        div()
                            .margin_start(space::XS)
                            .font_weight(FontWeight::NORMAL)
                            .child(format!("· {clock}"))
                    })),
            )
            .children(glyphs);
        let body = if open {
            div()
                .child(
                    Textarea::new(&self.notes.field)
                        .aria_label(text::analysis::comment_on(&subject)),
                )
                .into_any_element()
        } else {
            add_comment_button(palette, cx).into_any_element()
        };
        v_flex()
            .gap(space::S)
            .child(head)
            .child(body)
            .into_any_element()
    }

    fn symbols_button(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let node = self.node();
        let (page, path) = (cx.entity().downgrade(), self.path.clone());
        let nags = node.nags.clone().unwrap_or_default();
        let white_moved = node.ply % 2 == 1;
        Button::new("more-symbols")
            .ghost()
            .small()
            .size(kchess_ui::widgets::ICON_TARGET)
            .icon(icon("ellipsis"))
            .selected(!symbols::symbols_in(&nags).is_empty())
            .accessibility_label(text::analysis::MORE_SYMBOLS)
            .tooltip(text::analysis::MORE_SYMBOLS)
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                symbol_items(menu, &page, &path, &nags, white_moved)
            })
    }

    fn glyph_button(
        &self,
        (nag, glyph, label): (i64, &'static str, SharedString),
        on: bool,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        div()
            .id(SharedString::from(format!("glyph-{nag}")))
            .test_support()
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(label.clone())
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .min_w(px(26.))
            .h(px(24.))
            .px(space::XS)
            .flex()
            .items_center()
            .justify_center()
            .border_1()
            .rounded(radii::BOX)
            .text_size(font::SMALL)
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer()
            .when(on, |button| {
                button
                    .border_color(tint(palette.primary, Tint::Heavy))
                    .bg(tint(palette.primary, Tint::Soft))
                    .text_color(palette.highlighted)
            })
            .when(!on, |button| {
                button
                    .border_color(gpui_kit::transparent_black())
                    .text_color(palette.text_muted)
                    .press(
                        |button| button.bg(palette.accented).text_color(palette.text),
                        |button| button.bg(palette.pressed(palette.accented)),
                    )
            })
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                let path = this.path.clone();
                this.toggle_glyph(&path, nag, cx)
            }))
            .child(glyph)
    }
}

fn add_comment_button(palette: &Palette, cx: &Context<AnalysisPage>) -> impl IntoElement + use<> {
    h_flex()
        .id("add-comment")
        .test_support()
        .role(Role::Button)
        .keyboard_focus(palette.primary)
        .aria_label(text::analysis::ADD_A_COMMENT)
        .w_full()
        .gap(space::S)
        .px(space::M)
        .py(space::S)
        .border_1()
        .border_dashed()
        .border_color(palette.border_accented)
        .rounded(radii::BOX)
        .text_size(font::BODY)
        .text_color(palette.text_muted)
        .cursor_text()
        .press(
            |button| {
                button
                    .border_color(palette.primary)
                    .text_color(palette.text)
            },
            |button| button.bg(palette.accented),
        )
        .on_click(cx.listener(|this, _, window, cx| this.focus_notes(window, cx)))
        .child(icon("message-square-plus").size(icon_size::SMALL))
        .child(text::analysis::ADD_A_COMMENT)
        .child(div().flex_1())
        .child(
            div()
                .px(space::XS)
                .rounded(radii::SMALL)
                .border_1()
                .border_color(palette.border_accented)
                .text_size(font::CAPTION)
                .child("C"),
        )
}

#[cfg(test)]
mod tests {
    use super::with_glyph;

    #[test]
    fn a_glyph_replaces_the_last_and_comes_off_again() {
        assert_eq!(with_glyph(None, Some(5)), Some(vec![5]));
        assert_eq!(with_glyph(Some(&[5]), Some(2)), Some(vec![2]));
        assert_eq!(with_glyph(Some(&[2]), None), None);
    }
}
