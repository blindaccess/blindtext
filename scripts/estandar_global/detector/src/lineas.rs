//! Counts lines, and leaves out those of the tests.
use proc_macro2::Span;
use syn::spanned::Spanned;

pub fn lineas(inicio: Span, fin: Span) -> usize {
    fin.end().line.saturating_sub(inicio.start().line) + 1
}

pub fn es_prueba(atributos: &[syn::Attribute]) -> bool {
    atributos.iter().any(|atributo| {
        atributo.path().is_ident("cfg")
            && atributo
                .parse_args::<syn::Path>()
                .is_ok_and(|ruta| ruta.is_ident("test"))
    })
}

pub fn lineas_productivas(arbol: &syn::File, total: usize) -> usize {
    if es_prueba(&arbol.attrs) {
        return 0;
    }
    let mut excluidas = std::collections::BTreeSet::new();
    quitar_pruebas(&arbol.items, &mut excluidas);
    total.saturating_sub(excluidas.len())
}

fn quitar_pruebas(items: &[syn::Item], excluidas: &mut std::collections::BTreeSet<usize>) {
    for item in items {
        let atributos = match item {
            syn::Item::Mod(modulo) => &modulo.attrs,
            syn::Item::Fn(funcion) => &funcion.attrs,
            _ => continue,
        };
        if es_prueba(atributos) {
            let inicio = atributos.first().map_or(item.span(), Spanned::span);
            excluidas.extend(inicio.start().line..=item.span().end().line);
        } else if let syn::Item::Mod(modulo) = item
            && let Some((_, internos)) = &modulo.content
        {
            quitar_pruebas(internos, excluidas);
        }
    }
}
