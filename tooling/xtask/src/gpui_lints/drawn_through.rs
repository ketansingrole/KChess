use super::*;

struct Method<'a> {
    file: usize,
    owner: (String, String),
    item: &'a syn::ImplItemFn,
    draws: bool,
}

struct Impls<'a, 'f> {
    file: usize,
    folder: &'f str,
    found: &'f mut Vec<Method<'a>>,
}

impl<'a> Visit<'a> for Impls<'a, '_> {
    fn visit_item_mod(&mut self, item: &'a syn::ItemMod) {
        if !is_test(&item.attrs) {
            visit::visit_item_mod(self, item);
        }
    }

    fn visit_item_impl(&mut self, item: &'a syn::ItemImpl) {
        if is_test(&item.attrs) {
            return;
        }
        let syn::Type::Path(owner) = &*item.self_ty else {
            return;
        };
        let Some(owner) = owner.path.segments.last() else {
            return;
        };
        let view = item.trait_.as_ref().is_some_and(|(path, _)| {
            path.segments
                .last()
                .is_some_and(|last| last.ident == "Render" || last.ident == "RenderOnce")
        });
        for inner in &item.items {
            if let syn::ImplItem::Fn(function) = inner
                && !is_test(&function.attrs)
            {
                let name = function.sig.ident.to_string();
                if view && name != "render" {
                    continue;
                }
                self.found.push(Method {
                    file: self.file,
                    owner: (self.folder.to_string(), owner.ident.to_string()),
                    item: function,
                    draws: view || name.starts_with("render_"),
                });
            }
        }
    }
}

struct SelfCalls {
    borrowed: bool,
    names: Vec<String>,
}

impl<'ast> Visit<'ast> for SelfCalls {
    fn visit_expr_closure(&mut self, closure: &'ast syn::ExprClosure) {
        if self.borrowed && closure.asyncness.is_none() && names_self(&closure.body) {
            visit::visit_expr_closure(self, closure);
        }
    }

    fn visit_expr_async(&mut self, _: &'ast syn::ExprAsync) {}

    fn visit_item(&mut self, _: &'ast syn::Item) {}

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        for expr in macro_exprs(mac) {
            self.visit_expr(&expr);
        }
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if matches!(&*call.receiver, syn::Expr::Path(path) if path.path.is_ident("self")) {
            self.names.push(call.method.to_string());
        }
        visit::visit_expr_method_call(self, call);
    }
}

pub(super) fn drawn_through(files: &[(&str, &syn::File)]) -> Vec<(usize, Finding)> {
    let folders: Vec<String> = app_sources().collect();
    let mut methods = Vec::new();
    for (index, (path, file)) in files.iter().enumerate() {
        let folder = folders
            .iter()
            .find(|dir| path.starts_with(*dir))
            .map_or("", String::as_str);
        Impls {
            file: index,
            folder,
            found: &mut methods,
        }
        .visit_file(file);
    }
    let mut by_name: std::collections::HashMap<(&(String, String), String), Vec<usize>> =
        std::collections::HashMap::new();
    for (index, method) in methods.iter().enumerate() {
        by_name
            .entry((&method.owner, method.item.sig.ident.to_string()))
            .or_default()
            .push(index);
    }
    let mut reached: Vec<Option<String>> = vec![None; methods.len()];
    let mut queue: Vec<usize> = (0..methods.len()).filter(|&i| methods[i].draws).collect();
    while let Some(at) = queue.pop() {
        let method = &methods[at];
        let from = reached[at]
            .clone()
            .unwrap_or_else(|| method.item.sig.ident.to_string());
        let mut calls = SelfCalls {
            borrowed: borrows_self(&method.item.sig),
            names: Vec::new(),
        };
        calls.visit_block(&method.item.block);
        for name in calls.names {
            for &callee in by_name.get(&(&method.owner, name)).into_iter().flatten() {
                if !methods[callee].draws && reached[callee].is_none() {
                    reached[callee] = Some(from.clone());
                    queue.push(callee);
                }
            }
        }
    }
    let mut found = Vec::new();
    for (method, from) in methods.iter().zip(reached) {
        let Some(from) = from else {
            continue;
        };
        let mut lints = Lints::default();
        InRender {
            lints: &mut lints,
            borrowed: borrows_self(&method.item.sig),
        }
        .visit_block(&method.item.block);
        let name = &method.item.sig.ident;
        found.extend(lints.found.into_iter().map(|finding| {
            let message = format!("{} (`{name}` is drawn by `{from}`)", finding.message);
            (method.file, Finding { message, ..finding })
        }));
    }
    found
}
