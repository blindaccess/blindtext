//! Examines its own declarations; does not visit imports or members of an external contract.
use crate::recorrido::Detector;
use syn::visit::{self, Visit};

pub struct Glosario<'a, 'b> {
    pub detector: &'a mut Detector<'b>,
    pub prohibidos: &'a [String],
    externo: bool,
}

pub fn comprobar(detector: &mut Detector<'_>, arbol: &syn::File, prohibidos: &[String]) {
    Glosario {
        detector,
        prohibidos,
        externo: false,
    }
    .visit_file(arbol);
}

impl Glosario<'_, '_> {
    fn nombre(&mut self, nombre: &syn::Ident) {
        let texto = nombre.to_string();
        if self
            .prohibidos
            .iter()
            .any(|palabra| texto == *palabra || texto.ends_with(palabra))
        {
            self.detector
                .nombre_prohibido(&texto, nombre.span().start().line);
        }
    }
}

impl<'ast> Visit<'ast> for Glosario<'_, '_> {
    fn visit_item_struct(&mut self, nodo: &'ast syn::ItemStruct) {
        self.nombre(&nodo.ident);
        visit::visit_item_struct(self, nodo);
    }

    fn visit_item_enum(&mut self, nodo: &'ast syn::ItemEnum) {
        self.nombre(&nodo.ident);
        visit::visit_item_enum(self, nodo);
    }

    fn visit_item_trait(&mut self, nodo: &'ast syn::ItemTrait) {
        self.nombre(&nodo.ident);
        visit::visit_item_trait(self, nodo);
    }

    fn visit_item_fn(&mut self, nodo: &'ast syn::ItemFn) {
        self.nombre(&nodo.sig.ident);
        visit::visit_item_fn(self, nodo);
    }

    fn visit_item_impl(&mut self, nodo: &'ast syn::ItemImpl) {
        let anterior = self.externo;
        self.externo = nodo.trait_.is_some();
        visit::visit_item_impl(self, nodo);
        self.externo = anterior;
    }

    fn visit_impl_item_fn(&mut self, nodo: &'ast syn::ImplItemFn) {
        if !self.externo {
            self.nombre(&nodo.sig.ident);
        }
        visit::visit_impl_item_fn(self, nodo);
    }

    fn visit_trait_item_fn(&mut self, nodo: &'ast syn::TraitItemFn) {
        self.nombre(&nodo.sig.ident);
        visit::visit_trait_item_fn(self, nodo);
    }
}
