//! Converts Rust sources into measurements via syn's AST, without expanding macros.
#![forbid(unsafe_code)]
mod complexity;
mod duplication;
mod glossary;
mod lines;
mod model;
mod traversal;

use model::{Output, Source};
use std::io::{self, Read};
use syn::visit::Visit;

fn analyze(sources: &[Source]) -> Result<Output, String> {
    let mut findings = Vec::new();
    let mut functions = Vec::new();
    for source in sources {
        let tree = syn::parse_file(&source.code)
            .map_err(|error| format!("{}: {error}", source.file_path))?;
        let mut detector = traversal::detector(&source.file_path, &source.code);
        detector.visit_file(&tree);
        glossary::check(&mut detector, &tree, &source.glossary);
        detector.finish(&tree, source.is_productive);
        findings.extend(detector.findings);
        functions.extend(detector.functions);
    }
    Ok(Output {
        protocol: 1,
        findings,
        functions,
    })
}

fn run() -> Result<(), String> {
    let mut text = String::new();
    io::stdin()
        .read_to_string(&mut text)
        .map_err(|error| error.to_string())?;
    let sources: Vec<Source> = serde_json::from_str(&text).map_err(|error| error.to_string())?;
    let result = serde_json::to_string(&analyze(&sources)?).map_err(|error| error.to_string())?;
    println!("{result}");
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("error: detector AST: {error}");
        std::process::exit(1);
    }
}
