//! Keeps identities per symbol; line numbers are diagnostic only.
use crate::model::{Finding, Function};
use crate::{complexity::Decisions, lines};
use proc_macro2::Span;
use quote::ToTokens;
use std::collections::BTreeMap;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};

pub struct Detector<'a> {
    path: &'a str,
    code: &'a str,
    context: Vec<String>,
    ordinals: BTreeMap<String, usize>,
    public_methods: BTreeMap<String, usize>,
    pub findings: Vec<Finding>,
    pub functions: Vec<Function>,
}

pub fn detector<'a>(path: &'a str, code: &'a str) -> Detector<'a> {
    Detector {
        path,
        code,
        context: Vec::new(),
        ordinals: BTreeMap::new(),
        public_methods: BTreeMap::new(),
        findings: Vec::new(),
        functions: Vec::new(),
    }
}

impl Detector<'_> {
    fn subject(&self, name: &str) -> String {
        format!("{}::{name}", self.context.join("::"))
    }

    fn identity(&mut self, name: &str) -> String {
        let subject = self.subject(name);
        let count = self.ordinals.entry(subject.clone()).or_default();
        *count += 1;
        format!("{subject}@{count}")
    }

    fn check_rule(&mut self, rule: &str, subject: &str, measure: usize, limit: usize, line: usize) {
        if measure > limit {
            self.findings.push(Finding {
                rule: rule.to_owned(),
                file: self.path.to_owned(),
                subject: subject.to_owned(),
                measure,
                limit,
                line,
            });
        }
    }

    fn signature(&mut self, signature: &syn::Signature, subject: &str) {
        let count = signature
            .inputs
            .iter()
            .filter(|p| matches!(p, syn::FnArg::Typed(_)))
            .count();
        let line = signature.span().start().line;
        self.check_rule("parametros", subject, count, 5, line);
        if matches!(
            signature.ident.to_string().as_str(),
            "new" | "nuevo" | "nueva" | "crear" | "construir"
        ) {
            self.check_rule("dependencias_constructor", subject, count, 7, line);
        }
    }

    fn block(&mut self, subject: &str, start: Span, block: &syn::Block) {
        let line = start.start().line;
        self.check_rule(
            "lineas_funcion",
            subject,
            lines::lines(start, block.span()),
            50,
            line,
        );
        let mut decisions = Decisions::default();
        decisions.visit_block(block);
        self.check_rule("complejidad", subject, decisions.0 + 1, 10, line);
    }

    fn function(&mut self, signature: &syn::Signature, block: &syn::Block) {
        let name = signature.ident.to_string();
        let subject = self.identity(&name);
        let line = signature.span().start().line;
        self.signature(signature, &subject);
        self.block(&subject, signature.span(), block);
        self.functions.push(Function {
            file: self.path.to_owned(),
            subject,
            line,
            body: block.to_token_stream().to_string(),
            tokens: crate::duplication::count(block.to_token_stream()),
        });
        self.context.push(name);
        visit::visit_block(self, block);
        self.context.pop();
    }

    pub(crate) fn forbidden_name(&mut self, name: &str, line: usize) {
        let subject = self.identity(&format!("nombre:{name}"));
        self.check_rule("glosario", &subject, 1, 0, line);
    }

    pub fn finish(&mut self, tree: &syn::File, is_productive: bool) {
        if is_productive {
            let count = lines::productive_lines(tree, self.code.lines().count());
            self.check_rule("lineas_archivo", "archivo", count, 400, 1);
        }
        for (subject, count) in self.public_methods.clone() {
            self.check_rule("metodos_publicos", &subject, count, 10, 1);
        }
    }
}

impl<'ast> Visit<'ast> for Detector<'_> {
    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        self.function(&node.sig, &node.block);
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        self.function(&node.sig, &node.block);
    }

    fn visit_trait_item_fn(&mut self, node: &'ast syn::TraitItemFn) {
        if let Some(block) = &node.default {
            self.function(&node.sig, block);
        } else {
            let subject = self.identity(&node.sig.ident.to_string());
            self.signature(&node.sig, &subject);
        }
    }

    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        let kind = node.self_ty.to_token_stream().to_string();
        let type_identity = type_identity(&node.self_ty);
        let subject = self.subject(&format!("tipo:{type_identity}"));
        let count = node
            .items
            .iter()
            .filter(|item| match item {
                syn::ImplItem::Fn(method) => {
                    matches!(method.vis, syn::Visibility::Public(_)) || node.trait_.is_some()
                }
                _ => false,
            })
            .count();
        *self.public_methods.entry(subject).or_default() += count;
        let interface = node
            .trait_
            .as_ref()
            .map(|(path, _)| path.to_token_stream().to_string());
        let name = format!(
            "impl {kind}{}",
            interface.map_or(String::new(), |t| format!(" as {t}"))
        );
        self.context.push(name);
        visit::visit_item_impl(self, node);
        self.context.pop();
    }

    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        self.context.push(node.ident.to_string());
        visit::visit_item_mod(self, node);
        self.context.pop();
    }

    fn visit_item_trait(&mut self, node: &'ast syn::ItemTrait) {
        self.context.push(node.ident.to_string());
        visit::visit_item_trait(self, node);
        self.context.pop();
    }

    fn visit_expr(&mut self, node: &'ast syn::Expr) {
        match node {
            syn::Expr::Closure(closure) => self.closure(closure),
            syn::Expr::Async(case) => {
                let subject = self.identity("async");
                self.block(&subject, case.async_token.span, &case.block);
            }
            _ => (),
        }
        visit::visit_expr(self, node);
    }
}

impl Detector<'_> {
    fn closure(&mut self, closure: &syn::ExprClosure) {
        let subject = self.identity("closure");
        let line = closure.span().start().line;
        self.check_rule("parametros", &subject, closure.inputs.len(), 5, line);
        self.check_rule(
            "lineas_funcion",
            &subject,
            lines::lines(closure.span(), closure.body.span()),
            50,
            line,
        );
        let mut decisions = Decisions::default();
        decisions.visit_expr(&closure.body);
        self.check_rule("complejidad", &subject, decisions.0 + 1, 10, line);
    }
}

fn type_identity(kind: &syn::Type) -> String {
    if let syn::Type::Path(path) = kind {
        let mut plain = path.clone();
        for segment in &mut plain.path.segments {
            segment.arguments = syn::PathArguments::None;
        }
        plain.to_token_stream().to_string()
    } else {
        kind.to_token_stream().to_string()
    }
}
