//! Counts lines, and leaves out those of the tests.
use proc_macro2::Span;
use syn::spanned::Spanned;

pub fn lines(start: Span, end: Span) -> usize {
    end.end().line.saturating_sub(start.start().line) + 1
}

pub fn is_test(attributes: &[syn::Attribute]) -> bool {
    attributes.iter().any(|attribute| {
        attribute.path().is_ident("cfg")
            && attribute
                .parse_args::<syn::Path>()
                .is_ok_and(|path| path.is_ident("test"))
    })
}

pub fn productive_lines(tree: &syn::File, total: usize) -> usize {
    if is_test(&tree.attrs) {
        return 0;
    }
    let mut left_out = std::collections::BTreeSet::new();
    leave_out_tests(&tree.items, &mut left_out);
    total.saturating_sub(left_out.len())
}

fn leave_out_tests(items: &[syn::Item], left_out: &mut std::collections::BTreeSet<usize>) {
    for item in items {
        let attributes = match item {
            syn::Item::Mod(module) => &module.attrs,
            syn::Item::Fn(function) => &function.attrs,
            _ => continue,
        };
        if is_test(attributes) {
            let start = attributes.first().map_or(item.span(), Spanned::span);
            left_out.extend(start.start().line..=item.span().end().line);
        } else if let syn::Item::Mod(module) = item
            && let Some((_, inner)) = &module.content
        {
            leave_out_tests(inner, left_out);
        }
    }
}
