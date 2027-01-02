//! Examines its own declarations; does not visit imports or members of an external contract.
use crate::traversal::Detector;
use syn::visit::{self, Visit};

pub struct Glossary<'a, 'b> {
    pub detector: &'a mut Detector<'b>,
    pub forbidden: &'a [String],
    is_external: bool,
}

pub fn check(detector: &mut Detector<'_>, tree: &syn::File, forbidden: &[String]) {
    Glossary {
        detector,
        forbidden,
        is_external: false,
    }
    .visit_file(tree);
}

impl Glossary<'_, '_> {
    fn name(&mut self, name: &syn::Ident) {
        let text = name.to_string();
        if self
            .forbidden
            .iter()
            .any(|word| text == *word || text.ends_with(word))
        {
            self.detector
                .forbidden_name(&text, name.span().start().line);
        }
    }
}

impl<'ast> Visit<'ast> for Glossary<'_, '_> {
    fn visit_item_struct(&mut self, node: &'ast syn::ItemStruct) {
        self.name(&node.ident);
        visit::visit_item_struct(self, node);
    }

    fn visit_item_enum(&mut self, node: &'ast syn::ItemEnum) {
        self.name(&node.ident);
        visit::visit_item_enum(self, node);
    }

    fn visit_item_type(&mut self, node: &'ast syn::ItemType) {
        self.name(&node.ident);
        visit::visit_item_type(self, node);
    }

    fn visit_item_union(&mut self, node: &'ast syn::ItemUnion) {
        self.name(&node.ident);
        visit::visit_item_union(self, node);
    }

    fn visit_item_trait(&mut self, node: &'ast syn::ItemTrait) {
        self.name(&node.ident);
        visit::visit_item_trait(self, node);
    }

    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        self.name(&node.sig.ident);
        visit::visit_item_fn(self, node);
    }

    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        let previous = self.is_external;
        self.is_external = node.trait_.is_some();
        visit::visit_item_impl(self, node);
        self.is_external = previous;
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        if !self.is_external {
            self.name(&node.sig.ident);
        }
        visit::visit_impl_item_fn(self, node);
    }

    fn visit_trait_item_fn(&mut self, node: &'ast syn::TraitItemFn) {
        self.name(&node.sig.ident);
        visit::visit_trait_item_fn(self, node);
    }
}
