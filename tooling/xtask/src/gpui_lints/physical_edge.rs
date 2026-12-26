use syn::visit::{self, Visit};

use super::{Finding, line};

pub(super) const LINT: &str = "physical_edge";

const LEFT_TO_RIGHT_ONLY: [&str; 4] = [
    "crates/kchess-ui-board/src/board/",
    "crates/kchess-ui/src/direction.rs",
    "crates/kchess-ui/src/chart.rs",
    "crates/kchess-page-tournaments/src/timeline.rs",
];

const WITH_ARGUMENT: [(&str, &str); 10] = [
    ("pl", "pad_start"),
    ("pr", "pad_end"),
    ("ml", "margin_start"),
    ("mr", "margin_end"),
    ("left", "inset_start"),
    ("right", "inset_end"),
    ("border_l", "border_start"),
    ("border_r", "border_end"),
    ("rounded_l", "rounded_start"),
    ("rounded_r", "rounded_end"),
];

const ANY: [(&str, &str); 10] = [
    ("rounded_tl", "rounded_top_start"),
    ("rounded_tr", "rounded_top_end"),
    ("rounded_bl", "rounded_bottom_start"),
    ("rounded_br", "rounded_bottom_end"),
    ("text_left", "text_align_start"),
    ("text_right", "text_align_end"),
    ("justify_start", "justify_row_start"),
    ("justify_end", "justify_row_end"),
    ("left_0", "inset_start_0"),
    ("right_0", "inset_end_0"),
];

const SIZED_PREFIXES: [(&str, &str); 6] = [
    ("pl_", "pad_start"),
    ("pr_", "pad_end"),
    ("ml_", "margin_start"),
    ("mr_", "margin_end"),
    ("border_l_", "border_start"),
    ("border_r_", "border_end"),
];

pub(crate) fn applies_to(path: &str) -> bool {
    !super::literal_text::supports_tests(path)
        && !LEFT_TO_RIGHT_ONLY
            .iter()
            .any(|exempt| path.starts_with(exempt))
}

pub(super) fn found(file: &syn::File) -> Vec<Finding> {
    let mut read = PhysicalEdge::default();
    read.visit_file(file);
    read.found
}

fn logical_for(method: &str, has_argument: bool) -> Option<&'static str> {
    if has_argument
        && let Some((_, logical)) = WITH_ARGUMENT.iter().find(|(name, _)| *name == method)
    {
        return Some(logical);
    }
    if let Some((_, logical)) = ANY.iter().find(|(name, _)| *name == method) {
        return Some(logical);
    }
    SIZED_PREFIXES.iter().find_map(|(prefix, logical)| {
        method
            .strip_prefix(prefix)
            .filter(|size| !size.is_empty() && size.chars().all(|c| c.is_ascii_alphanumeric()))
            .map(|_| *logical)
    })
}

#[derive(Default)]
struct PhysicalEdge {
    found: Vec<Finding>,
}

impl<'ast> Visit<'ast> for PhysicalEdge {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if !super::is_test(&item.attrs) {
            visit::visit_item_mod(self, item);
        }
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if !super::is_test(&item.attrs) {
            visit::visit_item_fn(self, item);
        }
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        let method = call.method.to_string();
        if let Some(logical) = logical_for(&method, call.args.len() == 1) {
            self.found.push(Finding {
                line: line(call.method.span()),
                lint: LINT,
                message: format!(
                    "`{method}` is a physical edge, which stays put when the layout reads right \
                     to left: use `{logical}` from `kchess_ui::direction::LogicalEdges` (a \
                     drawing that must not mirror says why on the line before, \
                     `// gpui-lints: allow(physical_edge) <reason>`)"
                ),
            });
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        let written = quote::ToTokens::to_token_stream(&item.tree)
            .to_string()
            .replace(' ', "");
        if written.starts_with("gpui_kit::component::")
            && (written.contains("{h_flex")
                || written.contains(",h_flex")
                || written.ends_with("::h_flex"))
        {
            self.found.push(Finding {
                line: line(item.use_token.span),
                lint: LINT,
                message: "GPUI Kit's `h_flex` lays a row left to right in every language: use \
                          `kchess_ui::direction::h_flex`, which follows the layout direction"
                    .to_string(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines_of(text: &str) -> Vec<usize> {
        let file = syn::parse_file(text).expect("the snippet parses");
        found(&file)
            .into_iter()
            .map(|finding| finding.line)
            .collect()
    }

    #[test]
    fn physical_edges_and_gpui_kits_row_are_refused() {
        let text = r#"
use gpui_kit::component::{h_flex, v_flex};
fn draw() {
    div().pl(px(4.)).border_l_1().text_right().justify_end();
    div().left_0().rounded_tl(px(2.));
}
"#;
        assert_eq!(lines_of(text), vec![2, 4, 4, 4, 4, 5, 5]);
    }

    #[test]
    fn logical_edges_and_lookups_named_left_pass() {
        let text = r#"
use kchess_ui::direction::h_flex;
fn draw() {
    div().pad_start(px(4.)).border_start_1().text_align_end().justify_row_end();
    let _ = bounds.left();
    let _ = clock.left(side, now);
}
#[cfg(test)]
mod tests {
    fn draw() { div().pl(px(4.)); }
}
"#;
        assert_eq!(lines_of(text), Vec::<usize>::new());
    }
}
