//! Counts structured decisions; each closure is measured separately from its outer function.
use syn::visit::{self, Visit};
use syn::{BinOp, Expr, Item};

#[derive(Default)]
pub struct Decisiones(pub usize);

impl<'ast> Visit<'ast> for Decisiones {
    fn visit_item(&mut self, _nodo: &'ast Item) {}

    fn visit_pat_guard(&mut self, nodo: &'ast syn::PatGuard) {
        self.0 += 1;
        visit::visit_pat_guard(self, nodo);
    }

    fn visit_expr(&mut self, nodo: &'ast Expr) {
        let increment = match nodo {
            Expr::Closure(_) | Expr::Async(_) => return,
            Expr::If(_) | Expr::ForLoop(_) | Expr::While(_) | Expr::Try(_) => 1,
            Expr::Match(caso) => caso.arms.len().saturating_sub(1),
            Expr::Binary(binario) if matches!(binario.op, BinOp::And(_) | BinOp::Or(_)) => 1,
            _ => 0,
        };
        self.0 += increment;
        visit::visit_expr(self, nodo);
    }
}
