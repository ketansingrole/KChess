mod buttons;
mod drawn_through;
mod dropped_failure;
mod icon_per_label;
mod literal_text;
mod motion;
mod physical_edge;
mod render;
mod unguarded_answer;
mod unlogged_failure;
mod updates;

use std::path::Path;

use proc_macro2::Span;
use syn::spanned::Spanned as _;
use syn::visit::{self, Visit};

use crate::members::APP_SOURCES;
use crate::util::Result;
use drawn_through::drawn_through;
use dropped_failure::is_core_call;
use icon_per_label::{Labelled, literal, mixed_icons};
use render::{InRender, borrows_self, names_self};
use unguarded_answer::AsksCore;
use unlogged_failure::{failures, logs};
use updates::{SameUpdate, is_update, receiver};

#[derive(Debug, PartialEq)]
struct Finding {
    line: usize,
    lint: &'static str,
    message: String,
}

#[cfg(test)]
fn lint(text: &str) -> std::result::Result<Vec<Finding>, String> {
    let file = syn::parse_file(text).map_err(|cause| cause.to_string())?;
    let (mut found, _) = read(&file, text);
    let lines: Vec<&str> = text.lines().collect();
    found.extend(
        drawn_through(&[("", &file)])
            .into_iter()
            .map(|(_, finding)| finding)
            .filter(|finding| !allowed(&lines, finding.line, finding.lint)),
    );
    found.sort_by_key(|finding| finding.line);
    Ok(found)
}

fn read(file: &syn::File, text: &str) -> (Vec<Finding>, Vec<Labelled>) {
    let mut lints = Lints::default();
    lints.visit_file(file);
    let lines: Vec<&str> = text.lines().collect();
    let found = lints
        .found
        .into_iter()
        .filter(|finding| !allowed(&lines, finding.line, finding.lint))
        .collect();
    let labelled = lints
        .labelled
        .into_iter()
        .filter(|button| !allowed(&lines, button.line, "icon_per_label"))
        .collect();
    (found, labelled)
}

fn is_test(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attr| {
        let path = attr.path();
        path.is_ident("test")
            || path
                .segments
                .last()
                .is_some_and(|last| last.ident == "test")
            || (path.is_ident("cfg")
                && attr
                    .parse_args::<syn::Ident>()
                    .is_ok_and(|ident| ident == "test"))
    })
}

fn macro_exprs(mac: &syn::Macro) -> Vec<syn::Expr> {
    use syn::parse::Parser as _;
    syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated
        .parse2(mac.tokens.clone())
        .map(|exprs| exprs.into_iter().collect())
        .unwrap_or_default()
}

fn is_icon(expr: &syn::Expr) -> bool {
    match expr {
        syn::Expr::Call(call) => matches!(&*call.func, syn::Expr::Path(path)
            if path.path.segments.last().is_some_and(|last| last.ident == "icon" || last.ident.to_string().ends_with("_icon"))),
        syn::Expr::Path(path) => path.path.is_ident("glyph"),
        _ => false,
    }
}

fn button_named_by_trailing_icon(call: &syn::ExprCall) -> Option<&syn::ExprMethodCall> {
    let syn::Expr::Path(path) = &*call.func else {
        return None;
    };
    if !path
        .path
        .segments
        .last()
        .is_some_and(|last| last.ident == "trailing_icon")
    {
        return None;
    }
    match call.args.first() {
        Some(syn::Expr::MethodCall(button)) => Some(button),
        _ => None,
    }
}

fn line(span: Span) -> usize {
    span.start().line
}

#[derive(Default)]
struct Lints {
    found: Vec<Finding>,
    asks_core: bool,
    judged: std::collections::HashSet<(usize, usize)>,
    labelled: Vec<Labelled>,
}

impl Lints {
    fn report(&mut self, span: Span, lint: &'static str, message: impl Into<String>) {
        self.found.push(Finding {
            line: line(span),
            lint,
            message: message.into(),
        });
    }

    fn motion(&mut self, sig: &syn::Signature, block: &syn::Block) {
        for span in motion::unreduced(sig, block) {
            self.report(
                span,
                "unreduced_motion",
                "frame after frame with no `reduce_motion` read: hold the motion at its end \
                 while `cx.reduce_motion()`, as `widgets::progress_bar`'s glide does",
            );
        }
    }
}

impl<'ast> Visit<'ast> for Lints {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if !is_test(&item.attrs) {
            visit::visit_item_mod(self, item);
        }
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if !is_test(&item.attrs) {
            self.dropped(&item.block);
            self.motion(&item.sig, &item.block);
            let outer = self.asks_core;
            let mut asks = AsksCore(false);
            asks.visit_block(&item.block);
            self.asks_core = asks.0;
            visit::visit_item_fn(self, item);
            self.asks_core = outer;
        }
    }

    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        if !is_test(&item.attrs) {
            self.dropped(&item.block);
            self.motion(&item.sig, &item.block);
            let outer = self.asks_core;
            let mut asks = AsksCore(false);
            asks.visit_block(&item.block);
            self.asks_core = asks.0;
            visit::visit_impl_item_fn(self, item);
            self.asks_core = outer;
        }
    }

    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        if is_test(&item.attrs) {
            return;
        }
        let view = item.trait_.as_ref().and_then(|(path, _)| {
            let last = path.segments.last()?;
            (last.ident == "Render" || last.ident == "RenderOnce").then_some(())
        });
        for inner in &item.items {
            if let syn::ImplItem::Fn(function) = inner {
                let name = function.sig.ident.to_string();
                let draws = match view {
                    Some(()) => name == "render",
                    None => name.starts_with("render_"),
                };
                if draws {
                    let mut render = InRender {
                        lints: self,
                        borrowed: borrows_self(&function.sig),
                    };
                    render.visit_block(&function.block);
                }
            }
        }
        visit::visit_item_impl(self, item);
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let Some(lint) = color_or_shadow_call(call) {
            self.report(call.span(), lint.name(), lint.message());
        }
        if let Some(button) = button_named_by_trailing_icon(call) {
            self.button(button, true);
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        self.button(call, false);
        if SPACING.contains(&call.method.to_string().as_str())
            && call.args.first().is_some_and(is_literal_px)
        {
            self.report(
                call.method.span(),
                "literal_spacing",
                "a space written by hand: use the step of `kchess_ui::space` named for it, or a \
                 constant worked out from what it lines up with",
            );
        }
        let weighs_role = call.method == "font_weight" && chain_sets_role_size(&call.receiver);
        let sizes_weighed = call.method == "text_size"
            && call.args.first().is_some_and(is_role_size)
            && chain_has(&call.receiver, "font_weight");
        if weighs_role || sizes_weighed {
            self.report(
                call.method.span(),
                "raw_text_role",
                "a label, title, heading or figure given its own weight reads unlike the same \
                 role on other pages: use `theme::font::TextRole` (`.text_label()`, \
                 `.text_title()`, `.text_heading()`, `.text_display()`…)",
            );
        }
        if call.method == "label"
            && call.args.first().and_then(literal).as_deref() == Some("Try again")
            && chain_has_icon(&call.receiver, "rotate-cw")
        {
            self.report(
                call.method.span(),
                "hand_built_try_again",
                "Try again built by hand drifts in size and look from the others: use \
                 `widgets::try_again` in a failed load's place, `try_again_beside` among other \
                 actions, or `try_again_inline` in a line of text",
            );
        }
        if call.method == "opacity" && call.args.first().is_some_and(is_partial_literal) {
            self.report(
                call.method.span(),
                "raw_opacity",
                "a strength written out drifts from the same state's on other pages: fade with \
                 `theme::fade` (SUBDUED, DISABLED), a colour with a `theme::Tint` step, or name \
                 the board's in `theme::chess::fade`",
            );
        }
        if SHADOW_SIZES.contains(&call.method.to_string().as_str()) {
            let lint = Theme::Shadow;
            self.report(call.method.span(), lint.name(), lint.message());
        }
        if is_update(call)
            && let Some(syn::Expr::Closure(closure)) = call.args.iter().nth(1)
        {
            let entity = receiver(&call.receiver);
            let mut nested = SameUpdate {
                entity: &entity,
                found: Vec::new(),
            };
            nested.visit_expr(&closure.body);
            for span in nested.found {
                self.report(
                    span,
                    "reentrant_update",
                    format!(
                        "`{entity}` is updated inside its own `update`: GPUI panics on the second \
                         borrow. Use the closure's own entity and `cx`"
                    ),
                );
            }
        }
        if call.method == "detach" {
            self.detached(call);
        }
        if call.method == "text_size"
            && let Some(syn::Expr::Call(size)) = call.args.first()
            && let syn::Expr::Path(function) = &*size.func
            && function.path.is_ident("px")
            && matches!(size.args.first(), Some(syn::Expr::Lit(_)))
        {
            self.report(
                call.method.span(),
                "raw_text_size",
                "a text size written out drifts from the same role's size on other pages: use \
                 `theme::font` (BODY, SMALL, TITLE, HEADING…), or add a step to it",
            );
        }
        if call.method == "size"
            && is_icon(&call.receiver)
            && let Some(syn::Expr::Call(size)) = call.args.first()
            && let syn::Expr::Path(function) = &*size.func
            && function.path.is_ident("px")
            && matches!(size.args.first(), Some(syn::Expr::Lit(_)))
        {
            self.report(
                call.method.span(),
                "raw_icon_size",
                "an icon's size written out drifts from the same role's icon on other pages: use \
                 `theme::icon_size` (SMALL, MEDIUM, NAV…), or add a step to it",
            );
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_expr_binary(&mut self, binary: &'ast syn::ExprBinary) {
        let compares = matches!(
            binary.op,
            syn::BinOp::Lt(_) | syn::BinOp::Le(_) | syn::BinOp::Gt(_) | syn::BinOp::Ge(_)
        );
        let measures_window =
            |expr: &syn::Expr| chain_has(expr, "viewport_size") || reads_viewport_field(expr);
        if compares
            && ((measures_window(&binary.left) && is_literal_px(&binary.right))
                || (measures_window(&binary.right) && is_literal_px(&binary.left)))
        {
            self.report(
                binary.span(),
                "raw_breakpoint",
                "a breakpoint written out drifts from the others: take the page's \
                 `size_class::SizeClass` (Compact, Medium, Expanded), or name the width once \
                 beside what it lays out",
            );
        }
        visit::visit_expr_binary(self, binary);
    }

    fn visit_expr_struct(&mut self, written: &'ast syn::ExprStruct) {
        if written
            .path
            .segments
            .last()
            .is_some_and(|last| last.ident == "BoxShadow")
        {
            let lint = Theme::Shadow;
            self.report(written.span(), lint.name(), lint.message());
        }
        visit::visit_expr_struct(self, written);
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        for expr in macro_exprs(mac) {
            self.visit_expr(&expr);
        }
    }

    fn visit_local(&mut self, local: &'ast syn::Local) {
        if let syn::Pat::Wild(_) = &local.pat
            && let Some(init) = &local.init
            && let syn::Expr::MethodCall(call) = &*init.expr
            && is_update(call)
        {
            self.report(
                local.span(),
                "ignored_update",
                "`let _ =` throws the update's result away: a view that may have closed is \
                 `.ok()`, which says its `Err` alone may go unread",
            );
        }
        visit::visit_local(self, local);
    }

    fn visit_arm(&mut self, arm: &'ast syn::Arm) {
        self.unlogged(&arm.pat, |read| read.visit_expr(&arm.body));
        visit::visit_arm(self, arm);
    }

    fn visit_expr_if(&mut self, branch: &'ast syn::ExprIf) {
        if let syn::Expr::Let(binding) = &*branch.cond {
            self.unlogged(&binding.pat, |read| read.visit_block(&branch.then_branch));
        }
        visit::visit_expr_if(self, branch);
    }
}

const SPACING: &[&str] = &[
    "p", "px", "py", "pt", "pb", "pl", "pr", "m", "mx", "my", "mt", "mb", "ml", "mr", "gap",
    "gap_x", "gap_y",
];

fn is_partial_literal(expr: &syn::Expr) -> bool {
    let syn::Expr::Lit(syn::ExprLit {
        lit: syn::Lit::Float(value),
        ..
    }) = expr
    else {
        return false;
    };
    value
        .base10_parse::<f32>()
        .is_ok_and(|value| value > 0. && value < 1.)
}

const ROLE_SIZES: &[&str] = &["LARGE", "TITLE", "HEADING", "DISPLAY", "HERO", "GIANT"];

fn is_role_size(expr: &syn::Expr) -> bool {
    let syn::Expr::Path(size) = expr else {
        return false;
    };
    let segments: Vec<String> = size
        .path
        .segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect();
    matches!(segments.as_slice(), [.., module, step] if module == "font" && ROLE_SIZES.contains(&step.as_str()))
}

fn chain_has(expr: &syn::Expr, method: &str) -> bool {
    let mut link = expr;
    while let syn::Expr::MethodCall(call) = link {
        if call.method == method {
            return true;
        }
        link = &call.receiver;
    }
    false
}

fn reads_viewport_field(expr: &syn::Expr) -> bool {
    let syn::Expr::Field(field) = expr else {
        return false;
    };
    chain_has(&field.base, "viewport_size")
}

fn chain_has_icon(expr: &syn::Expr, glyph: &str) -> bool {
    let mut link = expr;
    while let syn::Expr::MethodCall(call) = link {
        if call.method == "icon"
            && let Some(syn::Expr::Call(icon)) = call.args.first()
            && icon.args.first().and_then(literal).as_deref() == Some(glyph)
        {
            return true;
        }
        link = &call.receiver;
    }
    false
}

fn chain_sets_role_size(expr: &syn::Expr) -> bool {
    let mut link = expr;
    while let syn::Expr::MethodCall(call) = link {
        if call.method == "text_size" && call.args.first().is_some_and(is_role_size) {
            return true;
        }
        link = &call.receiver;
    }
    false
}

const SHADOW_SIZES: &[&str] = &[
    "shadow_2xs",
    "shadow_xs",
    "shadow_sm",
    "shadow_md",
    "shadow_lg",
    "shadow_xl",
    "shadow_2xl",
];

const WIDGETS_DIR: &str = "crates/kchess-ui/src/widgets/";

const COLOR_CALLS: &[&str] = &["rgb", "rgba", "hsla", "hsl", "from_rgba8"];

const THEME_FILES: &[&str] = &[
    "crates/kchess-ui/src/theme.rs",
    "crates/kchess-ui/src/theme/",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Theme {
    Color,
    Shadow,
}

impl Theme {
    fn name(self) -> &'static str {
        match self {
            Theme::Color => "raw_color",
            Theme::Shadow => "ad_hoc_shadow",
        }
    }

    fn message(self) -> &'static str {
        match self {
            Theme::Color => {
                "a colour written out stays the same in light, dark and High contrast: take a \
                 role from `Palette`, a chess colour from `theme::chess`, or name it there"
            }
            Theme::Shadow => {
                "a shadow written out or picked by size: lift the surface with \
                 `.elevate(Elevation::Raised | Elevation::Overlay, palette)`, or draw an outline \
                 with `theme::elevation::ring`"
            }
        }
    }
}

fn color_or_shadow_call(call: &syn::ExprCall) -> Option<Theme> {
    let syn::Expr::Path(function) = &*call.func else {
        return None;
    };
    let segments = &function.path.segments;
    let last = segments.last()?.ident.to_string();
    let owner = segments
        .iter()
        .rev()
        .nth(1)
        .map(|segment| segment.ident.to_string());
    let literal = |expr: Option<&syn::Expr>| matches!(expr, Some(syn::Expr::Lit(_)));
    let plain = owner.is_none()
        || owner
            .as_deref()
            .is_some_and(|owner| owner == "gpui_kit" || owner == "Hsla");
    if COLOR_CALLS.contains(&last.as_str())
        || (plain && call.args.is_empty() && (last == "white" || last == "black"))
        || (last == "data_color" && literal(call.args.first()))
    {
        return Some(Theme::Color);
    }
    (last == "new" && owner.as_deref() == Some("BoxShadow")).then_some(Theme::Shadow)
}

fn is_literal_px(expr: &syn::Expr) -> bool {
    let is_number = |expr: &syn::Expr| match expr {
        syn::Expr::Lit(_) => true,
        syn::Expr::Unary(negative) => matches!(*negative.expr, syn::Expr::Lit(_)),
        _ => false,
    };
    if let syn::Expr::Unary(negative) = expr {
        return is_literal_px(&negative.expr);
    }
    let syn::Expr::Call(call) = expr else {
        return false;
    };
    let syn::Expr::Path(function) = &*call.func else {
        return false;
    };
    function
        .path
        .segments
        .last()
        .is_some_and(|last| last.ident == "px")
        && call.args.first().is_some_and(is_number)
}

fn allowed(lines: &[&str], line: usize, lint: &str) -> bool {
    let marker = format!("gpui-lints: allow({lint})");
    (line >= 2)
        .then(|| lines.get(line - 2))
        .flatten()
        .is_some_and(|before| before.contains(&marker))
}

fn is_test_file(path: &str) -> bool {
    path.contains("/e2e/") || path.contains("/tests/") || path.ends_with("/tests.rs")
}

pub fn check(repo: &Path) -> Result {
    let mut files = Vec::new();
    for dir in APP_SOURCES {
        crate::util::sources_under(repo, dir, &mut files)?;
    }
    let mut found = Vec::new();
    let mut labelled = Vec::new();
    let mut parsed = Vec::new();
    for (path, text) in files.iter().filter(|(path, _)| !is_test_file(path)) {
        let file = syn::parse_file(text).map_err(|cause| format!("{path}: {cause}"))?;
        let (mut findings, buttons) = read(&file, text);
        if THEME_FILES.iter().any(|theme| path.contains(theme)) {
            findings.retain(|finding| {
                ![Theme::Color.name(), Theme::Shadow.name(), "raw_opacity"].contains(&finding.lint)
            });
        }
        if literal_text::applies_to(path) {
            let lines: Vec<&str> = text.lines().collect();
            findings.extend(
                literal_text::found(&file)
                    .into_iter()
                    .filter(|finding| !allowed(&lines, finding.line, finding.lint)),
            );
        }
        if physical_edge::applies_to(path) {
            let lines: Vec<&str> = text.lines().collect();
            findings.extend(
                physical_edge::found(&file)
                    .into_iter()
                    .filter(|finding| !allowed(&lines, finding.line, finding.lint)),
            );
        }
        if path.contains(WIDGETS_DIR) {
            findings.retain(|finding| finding.lint != "hand_built_try_again");
        }
        labelled.extend(buttons.into_iter().map(|button| (path.clone(), button)));
        found.extend(findings.into_iter().map(|finding| {
            format!(
                "{path}:{}: {}: {}",
                finding.line, finding.lint, finding.message
            )
        }));
        parsed.push((path.as_str(), text.as_str(), file));
    }
    let syntax: Vec<(&str, &syn::File)> =
        parsed.iter().map(|(path, _, file)| (*path, file)).collect();
    for (index, finding) in drawn_through(&syntax) {
        let (path, text, _) = &parsed[index];
        let lines: Vec<&str> = text.lines().collect();
        if !allowed(&lines, finding.line, finding.lint) {
            found.push(format!(
                "{path}:{}: {}: {}",
                finding.line, finding.lint, finding.message
            ));
        }
    }
    found.extend(mixed_icons(&labelled));
    if found.is_empty() {
        return Ok(());
    }
    Err(format!(
        "{} GPUI mistake{} (tooling/xtask/src/gpui_lints.rs):\n{}",
        found.len(),
        if found.len() == 1 { "" } else { "s" },
        found.join("\n")
    ))
}

pub fn reads(file: &str) -> bool {
    file.ends_with(".rs") && APP_SOURCES.iter().any(|dir| file.starts_with(dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn lints_of(text: &str) -> Vec<(&'static str, usize)> {
        lint(text)
            .expect("the snippet parses")
            .into_iter()
            .map(|finding| (finding.lint, finding.line))
            .collect()
    }

    #[test]
    fn comparing_the_answer_with_the_field_it_overwrites_is_no_guard() {
        let reading = |condition: &str| {
            let text = r#"
impl Page {
    fn read(&mut self, cx: &mut Context<Self>) {
        let asked = cx.global::<AppCore>().request(calls::EngineStatus {});
        cx.spawn(async move |this, cx| {
            let ready = asked.await.is_ok();
            this.update(cx, |this, cx| {
                if CONDITION {
                    this.ready = ready;
                }
            })
            .ok();
        })
        .detach();
    }
}
"#;
            lints_of(&text.replace("CONDITION", condition))
                .into_iter()
                .filter(|(lint, _)| *lint == "unguarded_answer")
                .count()
        };
        assert_eq!(reading("this.ready != ready"), 1);
        assert_eq!(reading("this.events == events_before"), 0);
    }

    #[test]
    fn a_space_written_by_hand_is_refused_and_one_worked_out_is_not() {
        let text = r#"
fn row(picture: Pixels) -> Div {
    div()
        .p(px(14.))
        .gap(kchess_ui::space::S)
        .ml(px(-8.))
        .mr(-px(3.))
        .pl(picture + kchess_ui::space::S)
        .w(px(120.))
}
"#;
        assert_eq!(
            lints_of(text),
            [
                ("literal_spacing", 4),
                ("literal_spacing", 6),
                ("literal_spacing", 7)
            ]
        );
    }

    #[test]
    fn a_text_size_written_out_is_found() {
        let text = r#"
fn heading(size: Pixels) -> Div {
    div()
        .child(div().text_size(px(18.)).child("Team"))
        .child(div().text_size(font::HEADING).child("Event"))
        .child(div().text_size(size * 2.).child("Board"))
        .child(div().text_size(px(size.0)).child("Badge"))
}
"#;
        assert_eq!(lints_of(text), [("raw_text_size", 4)]);
    }

    #[test]
    fn an_icon_size_written_out_is_found() {
        let text = r#"
fn row(glyph: Icon, size: Pixels) -> Div {
    div()
        .child(icon("info").size(px(13.)))
        .child(glyph.size(px(18.)))
        .child(icon("info").size(icon_size::SMALL))
        .child(div().size(px(10.)))
        .child(icon("info").size(size))
}
"#;
        assert_eq!(lints_of(text), [("raw_icon_size", 4), ("raw_icon_size", 5)]);
    }

    #[test]
    fn a_colour_or_a_shadow_written_out_is_refused_and_one_from_the_theme_is_not() {
        let text = r#"
fn bar(palette: &Palette, hex: u32, unit: Pixels) -> Div {
    div()
        .bg(rgb(0x403d39))
        .text_color(gpui_kit::hsla(0., 0., 0., 0.4))
        .border_color(rgb(hex))
        .bg(palette.elevated)
        .shadow_md()
        .elevate(Elevation::Overlay, palette)
        .shadow(theme::elevation::ring(palette.text, px(2.)))
        .shadow(vec![BoxShadow {
            color: palette.text,
            offset: point(px(0.), px(12.)),
            blur_radius: px(32.),
            spread_radius: px(0.),
            inset: false,
        }])
        .bg(Hsla::white())
        .bg(data_color(0xffffff))
        .bg(data_color(look.light))
        .bg(Hsla::transparent_black())
        .child(board.white())
        .bg(theme::chess::eval_black())
}
"#;
        assert_eq!(
            lints_of(text),
            [
                ("raw_color", 4),
                ("raw_color", 5),
                ("raw_color", 6),
                ("ad_hoc_shadow", 8),
                ("ad_hoc_shadow", 11),
                ("raw_color", 18),
                ("raw_color", 19)
            ]
        );
    }

    #[test]
    fn a_heading_given_its_own_weight_is_refused_and_one_taking_its_role_is_not() {
        let text = r#"
fn titles() -> Div {
    div()
        .child(div().text_size(font::TITLE).font_weight(FontWeight::MEDIUM))
        .child(div().font_weight(FontWeight::BOLD).text_size(theme::font::HEADING))
        .child(div().text_size(font::BODY).font_weight(FontWeight::MEDIUM))
        .child(div().text_title())
        .child(div().text_size(font::DISPLAY))
}
"#;
        assert_eq!(lints_of(text), [("raw_text_role", 4), ("raw_text_role", 5)]);
    }

    #[test]
    fn a_strength_written_out_is_refused_and_a_named_one_is_not() {
        let text = r#"
fn faded(palette: &Palette, hidden: bool) -> Div {
    div()
        .opacity(0.6)
        .bg(palette.text.opacity(0.25))
        .opacity(theme::fade::DISABLED)
        .hover(|row| row.opacity(1.))
        .opacity(if hidden { 0. } else { 1. })
}
"#;
        assert_eq!(lints_of(text), [("raw_opacity", 4), ("raw_opacity", 5)]);
    }

    #[test]
    fn a_breakpoint_written_out_is_refused_and_a_size_class_is_not() {
        let text = r#"
fn bar(window: &Window) -> Div {
    let viewport = window.viewport_size();
    div()
        .when(window.viewport_size().width < px(560.), |bar| bar.px(space::M))
        .when(px(900.) <= window.viewport_size().width, |bar| bar.px(space::M))
        .when(SizeClass::of_page(window).is_compact(), |bar| bar.px(space::M))
        .when(window.viewport_size().width >= TOP_BAR_ROOMY_FROM, |bar| bar.px(space::M))
        .when(width < px(400.), |bar| bar.px(space::M))
}
"#;
        assert_eq!(
            lints_of(text),
            [("raw_breakpoint", 5), ("raw_breakpoint", 6)]
        );
    }

    #[test]
    fn try_again_built_by_hand_is_refused_and_the_widgets_are_not() {
        let text = r#"
fn retry() -> Div {
    div()
        .child(Button::new("retry").small().icon(icon("rotate-cw")).label("Try again"))
        .child(widgets::text_button("retry").icon(icon("rotate-cw")).label("Try again"))
        .child(Button::new("again").outline().label("Try again"))
        .child(widgets::try_again_beside("retry"))
}
"#;
        assert_eq!(
            lints_of(text),
            [("hand_built_try_again", 4), ("hand_built_try_again", 5)]
        );
    }

    #[test]
    fn an_icon_only_small_button_is_refused_and_one_given_its_target_is_not() {
        let text = r#"
fn row() -> Div {
    div()
        .child(Button::new("flip").ghost().small().icon(icon("arrow-up-down")).accessibility_label("Flip"))
        .child(Button::new("flip").small().size(widgets::ICON_TARGET).icon(icon("x")).accessibility_label("Close"))
        .child(Button::new("save").small().icon(icon("save")).label("Save"))
        .child(Button::new("big").icon(icon("x")).accessibility_label("Close"))
}
"#;
        assert_eq!(lints_of(text), [("small_icon_button", 4)]);
    }

    #[test]
    fn a_label_given_its_own_weight_is_refused() {
        let text = r#"
fn row() -> Div {
    div()
        .child(div().text_size(font::LARGE).font_weight(FontWeight::MEDIUM))
        .child(div().text_label())
        .child(div().text_size(font::LARGE))
}
"#;
        assert_eq!(lints_of(text), [("raw_text_role", 4)]);
    }

    #[test]
    fn the_app_keeps_the_gpui_rules() {
        check(&crate::util::root()).unwrap_or_else(|found| panic!("{found}"));
    }
}
