//! Keeps identities per symbol; line numbers are diagnostic only.
use crate::modelo::{Funcion, Hallazgo};
use crate::{complejidad::Decisiones, lineas};
use proc_macro2::Span;
use quote::ToTokens;
use std::collections::BTreeMap;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};

pub struct Detector<'a> {
    ruta: &'a str,
    codigo: &'a str,
    contexto: Vec<String>,
    ordinales: BTreeMap<String, usize>,
    publicos: BTreeMap<String, usize>,
    pub hallazgos: Vec<Hallazgo>,
    pub funciones: Vec<Funcion>,
}

pub fn nuevo<'a>(ruta: &'a str, codigo: &'a str) -> Detector<'a> {
    Detector {
        ruta,
        codigo,
        contexto: Vec::new(),
        ordinales: BTreeMap::new(),
        publicos: BTreeMap::new(),
        hallazgos: Vec::new(),
        funciones: Vec::new(),
    }
}

impl Detector<'_> {
    fn sujeto(&self, nombre: &str) -> String {
        format!("{}::{nombre}", self.contexto.join("::"))
    }

    fn identidad(&mut self, nombre: &str) -> String {
        let sujeto = self.sujeto(nombre);
        let cantidad = self.ordinales.entry(sujeto.clone()).or_default();
        *cantidad += 1;
        format!("{sujeto}@{cantidad}")
    }

    fn medir(&mut self, regla: &str, sujeto: &str, medida: usize, tope: usize, linea: usize) {
        if medida > tope {
            self.hallazgos.push(Hallazgo {
                regla: regla.to_owned(),
                archivo: self.ruta.to_owned(),
                sujeto: sujeto.to_owned(),
                medida,
                tope,
                linea,
            });
        }
    }

    fn firma(&mut self, firma: &syn::Signature, sujeto: &str) {
        let cantidad = firma
            .inputs
            .iter()
            .filter(|p| matches!(p, syn::FnArg::Typed(_)))
            .count();
        let linea = firma.span().start().line;
        self.medir("parametros", sujeto, cantidad, 5, linea);
        if matches!(
            firma.ident.to_string().as_str(),
            "new" | "nuevo" | "nueva" | "crear" | "construir"
        ) {
            self.medir("dependencias_constructor", sujeto, cantidad, 7, linea);
        }
    }

    fn bloque(&mut self, sujeto: &str, inicio: Span, bloque: &syn::Block) {
        let linea = inicio.start().line;
        self.medir(
            "lineas_funcion",
            sujeto,
            lineas::lineas(inicio, bloque.span()),
            50,
            linea,
        );
        let mut decisions = Decisiones::default();
        decisions.visit_block(bloque);
        self.medir("complejidad", sujeto, decisions.0 + 1, 10, linea);
    }

    fn funcion(&mut self, firma: &syn::Signature, bloque: &syn::Block) {
        let nombre = firma.ident.to_string();
        let sujeto = self.identidad(&nombre);
        let linea = firma.span().start().line;
        self.firma(firma, &sujeto);
        self.bloque(&sujeto, firma.span(), bloque);
        self.funciones.push(Funcion {
            archivo: self.ruta.to_owned(),
            sujeto,
            linea,
            cuerpo: bloque.to_token_stream().to_string(),
            tokens: crate::duplicacion::cantidad(bloque.to_token_stream()),
        });
        self.contexto.push(nombre);
        visit::visit_block(self, bloque);
        self.contexto.pop();
    }

    pub(crate) fn nombre_prohibido(&mut self, nombre: &str, linea: usize) {
        let sujeto = self.identidad(&format!("nombre:{nombre}"));
        self.medir("glosario", &sujeto, 1, 0, linea);
    }

    pub fn finalizar(&mut self, arbol: &syn::File, productivo: bool) {
        if productivo {
            let cantidad = lineas::lineas_productivas(arbol, self.codigo.lines().count());
            self.medir("lineas_archivo", "archivo", cantidad, 400, 1);
        }
        for (sujeto, cantidad) in self.publicos.clone() {
            self.medir("metodos_publicos", &sujeto, cantidad, 10, 1);
        }
    }
}

impl<'ast> Visit<'ast> for Detector<'_> {
    fn visit_item_fn(&mut self, nodo: &'ast syn::ItemFn) {
        self.funcion(&nodo.sig, &nodo.block);
    }

    fn visit_impl_item_fn(&mut self, nodo: &'ast syn::ImplItemFn) {
        self.funcion(&nodo.sig, &nodo.block);
    }

    fn visit_trait_item_fn(&mut self, nodo: &'ast syn::TraitItemFn) {
        if let Some(bloque) = &nodo.default {
            self.funcion(&nodo.sig, bloque);
        } else {
            let sujeto = self.identidad(&nodo.sig.ident.to_string());
            self.firma(&nodo.sig, &sujeto);
        }
    }

    fn visit_item_impl(&mut self, nodo: &'ast syn::ItemImpl) {
        let tipo = nodo.self_ty.to_token_stream().to_string();
        let identidad_tipo = identidad_tipo(&nodo.self_ty);
        let sujeto = self.sujeto(&format!("tipo:{identidad_tipo}"));
        let cantidad = nodo
            .items
            .iter()
            .filter(|item| match item {
                syn::ImplItem::Fn(metodo) => {
                    matches!(metodo.vis, syn::Visibility::Public(_)) || nodo.trait_.is_some()
                }
                _ => false,
            })
            .count();
        *self.publicos.entry(sujeto).or_default() += cantidad;
        let interfaz = nodo
            .trait_
            .as_ref()
            .map(|(ruta, _)| ruta.to_token_stream().to_string());
        let nombre = format!(
            "impl {tipo}{}",
            interfaz.map_or(String::new(), |t| format!(" as {t}"))
        );
        self.contexto.push(nombre);
        visit::visit_item_impl(self, nodo);
        self.contexto.pop();
    }

    fn visit_item_mod(&mut self, nodo: &'ast syn::ItemMod) {
        self.contexto.push(nodo.ident.to_string());
        visit::visit_item_mod(self, nodo);
        self.contexto.pop();
    }

    fn visit_item_trait(&mut self, nodo: &'ast syn::ItemTrait) {
        self.contexto.push(nodo.ident.to_string());
        visit::visit_item_trait(self, nodo);
        self.contexto.pop();
    }

    fn visit_expr(&mut self, nodo: &'ast syn::Expr) {
        match nodo {
            syn::Expr::Closure(cierre) => self.cierre(cierre),
            syn::Expr::Async(caso) => {
                let sujeto = self.identidad("async");
                self.bloque(&sujeto, caso.async_token.span, &caso.block);
            }
            _ => (),
        }
        visit::visit_expr(self, nodo);
    }
}

impl Detector<'_> {
    fn cierre(&mut self, cierre: &syn::ExprClosure) {
        let sujeto = self.identidad("closure");
        let linea = cierre.span().start().line;
        self.medir("parametros", &sujeto, cierre.inputs.len(), 5, linea);
        self.medir(
            "lineas_funcion",
            &sujeto,
            lineas::lineas(cierre.span(), cierre.body.span()),
            50,
            linea,
        );
        let mut decisions = Decisiones::default();
        decisions.visit_expr(&cierre.body);
        self.medir("complejidad", &sujeto, decisions.0 + 1, 10, linea);
    }
}

fn identidad_tipo(tipo: &syn::Type) -> String {
    if let syn::Type::Path(ruta) = tipo {
        let mut camino = ruta.clone();
        for segmento in &mut camino.path.segments {
            segmento.arguments = syn::PathArguments::None;
        }
        camino.to_token_stream().to_string()
    } else {
        tipo.to_token_stream().to_string()
    }
}
