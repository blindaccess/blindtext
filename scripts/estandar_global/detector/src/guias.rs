//! Recognizes real comments: a literal that looks like a comment does not certify a guide.
use proc_macro2::Span;
use syn::spanned::Spanned;

pub fn lineas(inicio: Span, fin: Span) -> usize {
    fin.end().line.saturating_sub(inicio.start().line) + 1
}

/// Says whether the block that closes `cierre` carries the guide `// fin de <nombre>`.
///
/// It is valid after the brace and, when the line continues with more code (`} else {`, `}) {`), as
/// the last line inside the block: there a comment cannot go after the brace, because it would eat
/// what follows, and rustfmt leaves the guide inside. In both cases the name must be that of the
/// branch.
pub fn tiene_guia(codigo: &str, cierre: Span, nombre: &str) -> bool {
    guia_tras_la_llave(codigo, cierre, nombre)
        || (sigue_la_linea(codigo, cierre) && guia_antes_de_la_llave(codigo, cierre, nombre))
}

/// the text of the brace's line, from the character that follows it.
fn resto_de_la_linea(codigo: &str, cierre: Span) -> Option<String> {
    let posicion = cierre.end();
    let linea = codigo.lines().nth(posicion.line.saturating_sub(1))?;
    Some(linea.chars().skip(posicion.column).collect())
}

fn es_la_guia(comentario: &str, nombre: &str) -> bool {
    comentario.trim() == format!("fin de {nombre}")
}

/// The guide after the brace: `} // fin de if`, also with the separators of an expression.
fn guia_tras_la_llave(codigo: &str, cierre: Span, nombre: &str) -> bool {
    let Some(resto) = resto_de_la_linea(codigo, cierre) else {
        return false;
    };
    let Some(comentario) = resto
        .trim_start()
        .trim_start_matches([';', ',', ')', ']'])
        .trim_start()
        .strip_prefix("//")
    else {
        return false;
    };
    es_la_guia(comentario, nombre)
}

/// says whether after the brace the line continues with code, and not only with separators or the
/// guide: that is what prevents putting the comment after the brace.
fn sigue_la_linea(codigo: &str, cierre: Span) -> bool {
    let Some(resto) = resto_de_la_linea(codigo, cierre) else {
        return false;
    };
    let resto = resto
        .trim_start()
        .trim_start_matches([';', ',', ')', ']'])
        .trim_start();
    !resto.is_empty() && !resto.starts_with("//")
}

/// the guide inside the block, on the last line before the brace: alone or at the end of the last
/// statement, which is where rustfmt leaves it without adding lines.
fn guia_antes_de_la_llave(codigo: &str, cierre: Span, nombre: &str) -> bool {
    let Some(anterior) = cierre
        .start()
        .line
        .checked_sub(1)
        .and_then(|numero| numero.checked_sub(1))
        .and_then(|indice| codigo.lines().nth(indice))
    else {
        return false;
    };
    let Some((_, comentario)) = anterior.rsplit_once("//") else {
        return false;
    };
    es_la_guia(comentario, nombre)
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
