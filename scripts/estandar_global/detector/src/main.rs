//! Converts Rust sources into measurements via syn's AST, without expanding macros.
#![forbid(unsafe_code)]
mod complejidad;
mod duplicacion;
mod glosario;
mod lineas;
mod modelo;
mod recorrido;

use modelo::{Fuente, Salida};
use std::io::{self, Read};
use syn::visit::Visit;

fn analizar(fuentes: &[Fuente]) -> Result<Salida, String> {
    let mut hallazgos = Vec::new();
    let mut funciones = Vec::new();
    for fuente in fuentes {
        let arbol = syn::parse_file(&fuente.codigo)
            .map_err(|error| format!("{}: {error}", fuente.file_path))?;
        let mut detector = recorrido::nuevo(&fuente.file_path, &fuente.codigo);
        detector.visit_file(&arbol);
        glosario::comprobar(&mut detector, &arbol, &fuente.glosario);
        detector.finalizar(&arbol, fuente.productivo);
        hallazgos.extend(detector.hallazgos);
        funciones.extend(detector.funciones);
    }
    Ok(Salida {
        protocolo: 1,
        hallazgos,
        funciones,
    })
}

fn ejecutar() -> Result<(), String> {
    let mut texto = String::new();
    io::stdin()
        .read_to_string(&mut texto)
        .map_err(|error| error.to_string())?;
    let fuentes: Vec<Fuente> = serde_json::from_str(&texto).map_err(|error| error.to_string())?;
    let resultado =
        serde_json::to_string(&analizar(&fuentes)?).map_err(|error| error.to_string())?;
    println!("{resultado}");
    Ok(())
}

fn main() {
    if let Err(error) = ejecutar() {
        eprintln!("error: detector AST: {error}");
        std::process::exit(1);
    }
}
