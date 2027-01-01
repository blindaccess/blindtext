//! Counts structured decisions; each closure is measured separately from its outer function.
use syn::visit::{self, Visit};
use syn::{BinOp, Expr, Item};

#[derive(Default)]
pub struct Decisions(pub usize);

impl<'ast> Visit<'ast> for Decisions {
    fn visit_item(&mut self, _node: &'ast Item) {}

    fn visit_pat_guard(&mut self, node: &'ast syn::PatGuard) {
        self.0 += 1;
        visit::visit_pat_guard(self, node);
    }

    fn visit_expr(&mut self, node: &'ast Expr) {
        let increment = match node {
            Expr::Closure(_) | Expr::Async(_) => return,
            Expr::If(_) | Expr::ForLoop(_) | Expr::While(_) | Expr::Try(_) => 1,
            Expr::Match(case) => case.arms.len().saturating_sub(1),
            Expr::Binary(binary) if matches!(binary.op, BinOp::And(_) | BinOp::Or(_)) => 1,
            _ => 0,
        };
        self.0 += increment;
        visit::visit_expr(self, node);
    }
}
