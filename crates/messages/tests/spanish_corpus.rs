//! corpus written with project vocabulary; it is not a capture of applications.
#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

use messages::{ContentKind, NormalizationOptions, normalize};

#[test]
fn normalizes_spanish_corpus_by_explicit_context() {
    let corpus = include_str!("../../../docs/pruebas/corpus-espanol.tsv");
    let mut checked = std::collections::BTreeSet::new();
    for text_line in corpus
        .lines()
        .filter(|text_line| !text_line.starts_with('#') && !text_line.is_empty())
    {
        let mut data_fields = text_line.splitn(3, '\t');
        let context = data_fields.next().unwrap();
        let input_entry = data_fields.next().unwrap();
        let anticipated = data_fields.next().unwrap();
        let options = NormalizationOptions {
            contents_value: match context {
                "ruta" => ContentKind::DirectoryPath,
                "correo" => ContentKind::Mail,
                "url" => ContentKind::Url,
                _ => ContentKind::TextContent,
            },
            separate_identifiers: context == "identificador",
            score: if context == "matematicas" {
                domain::PunctuationLevel::Everyone
            } else {
                domain::PunctuationLevel::NothingSelected
            },
            ..NormalizationOptions::default()
        };
        let mut output_result = String::new();
        normalize(input_entry, options, &mut output_result).unwrap();
        assert_eq!(
            output_result, anticipated,
            "entrada {input_entry:?}, contexto {context}"
        );
        checked.insert(context);
    }
    // each context has its own rules, so none of them may be missing
    let expected = [
        "correo",
        "identificador",
        "matematicas",
        "ruta",
        "texto",
        "url",
    ];
    assert!(checked.into_iter().eq(expected));
}
