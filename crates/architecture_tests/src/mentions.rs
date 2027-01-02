//! second net of the architecture test: searches the code for the names of other own crates.

use crate::cleaner::clean_up;
use crate::layers::{Layer, evaluate_dependency, layer_of};
use crate::lexicon::{Element, Token, tokenize};
use crate::source_items::FileSource;
use crate::violations::{Provenance, Violation};

/// an own crate named in the code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mention {
    pub text_line: usize,
    pub object_name: String,
}

/// keywords that end before a global path. The others, `crate`, `self`, `super` and `Self`, are part of
/// a path.
const WORDS_BEFORE_PATH: [&str; 24] = [
    "as", "async", "await", "break", "const", "dyn", "else", "fn", "for", "if", "impl", "in",
    "let", "loop", "match", "move", "mut", "pub", "ref", "return", "unsafe", "use", "where",
    "while",
];

fn element(tokens: &[Token], item_index: Option<usize>) -> Option<&Element> {
    item_index
        .and_then(|i| tokens.get(i))
        .map(|token| &token.element)
}

fn token(tokens: &[Token], item_index: Option<usize>) -> Option<&Token> {
    item_index.and_then(|i| tokens.get(i))
}

/// `true` if a crate name starts at `tokens[i]` inside a `use`: right after `use`, after `use ::`,
/// or at the start of an item in a `use { ... }` group.
fn starts_name_in_use(tokens: &[Token], i: usize, groups: &[bool]) -> bool {
    let previous = token(tokens, i.checked_sub(1));
    match groups.last() {
        None => {
            previous.is_some_and(|t| t.is_keyword("use"))
                || (previous.is_some_and(Token::is_two_points)
                    && token(tokens, i.checked_sub(2)).is_some_and(|t| t.is_keyword("use")))
        }
        Some(true) => previous.is_some_and(|t| t.is_symbol('{') || t.is_symbol(',')),
        Some(false) => false,
    }
}

/// `true` if `tokens[i]` is an intermediate segment of a path (`a::NAME::b`), not its start.
fn is_segment_intermediate(tokens: &[Token], i: usize) -> bool {
    if !token(tokens, i.checked_sub(1)).is_some_and(Token::is_two_points) {
        return false;
    }
    match element(tokens, i.checked_sub(2)) {
        Some(Element::Word(lexical_item)) => {
            tokens[i - 2].is_raw || !WORDS_BEFORE_PATH.contains(&lexical_item.as_str())
        }
        // the arrow of a result or of a branch ends no type
        Some(Element::Symbol('>')) => !matches!(
            element(tokens, i.checked_sub(3)),
            Some(Element::Symbol('-' | '='))
        ),
        Some(Element::Symbol(')' | ']')) => true,
        _ => false,
    }
}

/// the `use` that is being read: for each open group, whether crate names start in it.
#[derive(Default)]
struct UseItem {
    groups: Vec<bool>,
}

impl UseItem {
    /// reads one token. returns whether it names a crate.
    fn names_crate(&mut self, tokens: &[Token], i: usize) -> bool {
        match &tokens[i].element {
            Element::Symbol('{') => {
                let root = starts_name_in_use(tokens, i, &self.groups);
                self.groups.push(root);
                false
            }
            Element::Symbol('}') => {
                self.groups.pop();
                false
            }
            Element::Word(_) => starts_name_in_use(tokens, i, &self.groups),
            Element::Symbol(_) | Element::TwoPoints => false,
        }
    }
}

/// `true` if the word at `tokens[i]`, outside a `use`, is the start of a path or an `extern crate`.
fn names_crate_in_path(tokens: &[Token], i: usize) -> bool {
    let previous = token(tokens, i.checked_sub(1));
    let is_field_or_method = previous.is_some_and(|t| t.is_symbol('.'));
    let continues_path = token(tokens, Some(i + 1)).is_some_and(Token::is_two_points);
    let is_extern_crate = previous.is_some_and(|t| t.is_keyword("crate"))
        && token(tokens, i.checked_sub(2)).is_some_and(|t| t.is_keyword("extern"));
    !is_field_or_method
        && !is_segment_intermediate(tokens, i)
        && (continues_path || is_extern_crate)
}

/// searches for the crate names that `is_candidate` accepts, in the forms `use x`, `use x::...`,
/// `use { x, ... }`, `extern crate x` and the path `x::...`. It receives tokens of already clean
/// code.
pub fn mentions_of_crates(tokens: &[Token], is_candidate: impl Fn(&str) -> bool) -> Vec<Mention> {
    let mut mentions = Vec::new();
    let mut open_use: Option<UseItem> = None;
    for (i, lexeme) in tokens.iter().enumerate() {
        let names_crate = match &mut open_use {
            Some(item) => item.names_crate(tokens, i),
            None => names_crate_in_path(tokens, i),
        };
        // the `use<...>` of a precise capture imports nothing
        let is_import = lexeme.is_keyword("use")
            && !token(tokens, Some(i + 1)).is_some_and(|next| next.is_symbol('<'));
        if open_use.is_none() && is_import {
            open_use = Some(UseItem::default());
        } else if lexeme.is_symbol(';') {
            open_use = None;
        } else if let Element::Word(object_name) = &lexeme.element
            && names_crate
            && is_candidate(object_name)
        {
            mentions.push(Mention {
                text_line: lexeme.text_line,
                object_name: object_name.clone(),
            });
        }
    }
    mentions
}

/// checks the files of `origin_state`: each other own crate it names must be allowed. Test crates may
/// name any crate, because in development they have no limit.
#[must_use]
pub fn check_mentions(
    origin_state: &str,
    owned_items: &[&str],
    files: &[FileSource],
) -> Vec<Violation> {
    if layer_of(origin_state).is_some_and(Layer::is_of_test) {
        return Vec::new();
    }
    let mut violations = Vec::new();
    for file_item in files {
        let tokens = tokenize(&clean_up(&file_item.contents_value));
        let is_other_own =
            |object_name: &str| object_name != origin_state && owned_items.contains(&object_name);
        for mention in mentions_of_crates(&tokens, is_other_own) {
            violations.extend(evaluate_dependency(
                origin_state,
                &mention.object_name,
                Provenance::TextContent {
                    file_path: file_item.file_path.clone(),
                    text_line: mention.text_line,
                },
            ));
        }
    }
    violations.sort();
    violations.dedup();
    violations
}

#[cfg(test)]
mod test_suite {
    use super::*;

    const OWN: [&str; 5] = [
        "domain",
        "application_layer",
        "infrastructure_speech",
        "startup_layer",
        "architecture_tests",
    ];

    fn names(source_code: &str) -> Vec<(usize, String)> {
        let tokens = tokenize(&clean_up(source_code));
        mentions_of_crates(&tokens, |n| OWN.contains(&n))
            .into_iter()
            .map(|m| (m.text_line, m.object_name))
            .collect()
    }

    fn one(text_line: usize, object_name: &str) -> Vec<(usize, String)> {
        vec![(text_line, object_name.to_owned())]
    }

    #[test]
    fn detects_use_with_and_without_path() {
        assert_eq!(names("use domain;"), one(1, "domain"));
        assert_eq!(names("use domain::Rol;"), one(1, "domain"));
        assert_eq!(names("use domain as d;"), one(1, "domain"));
        assert_eq!(names("pub use domain::Rol;"), one(1, "domain"));
        assert_eq!(names("pub(crate) use domain::Rol;"), one(1, "domain"));
        assert_eq!(names("use ::domain::Rol;"), one(1, "domain"));
        assert_eq!(names("use ::domain;"), one(1, "domain"));
    }

    #[test]
    fn detects_use_statement_split_across_lines() {
        assert_eq!(names("use\n    domain::Rol;"), one(2, "domain"));
    }

    #[test]
    fn detects_use_groups() {
        assert_eq!(
            names("use {domain::Rol, infrastructure_speech::Voz};"),
            [
                (1, "domain".to_owned()),
                (1, "infrastructure_speech".to_owned())
            ]
        );
        assert_eq!(names("use {domain, application_layer};").len(), 2);
    }

    #[test]
    fn detects_paths_in_message_body() {
        assert_eq!(names("fn f() { domain::g(); }"), one(1, "domain"));
        assert_eq!(names("let x: domain::Rol = y;"), one(1, "domain"));
        assert_eq!(names("let x = ::domain::g();"), one(1, "domain"));
        assert_eq!(names("let x = <domain::T as Otro>::f();"), one(1, "domain"));
    }

    // A condition or another keyword before the path is not a part of it.
    #[test]
    fn detects_global_paths_after_a_keyword() {
        for keyword in ["if", "while", "match", "return", "break", "else if", "in"] {
            let source = format!("\n{keyword} ::infrastructure_speech::ready() {{}}");
            assert_eq!(names(&source), one(2, "infrastructure_speech"), "{keyword}");
            let source = format!("{keyword} local::infrastructure_speech::ready() {{}}");
            assert_eq!(names(&source), [], "{keyword}");
        }
        assert_eq!(names("r#if::infrastructure_speech::ready();"), []);
    }

    // The list of what an opaque type captures looks like an import, and hides nothing after it.
    #[test]
    fn a_precise_capture_is_not_an_import() {
        let source = "fn f() -> impl Copy + use<> { infrastructure_speech::g() }\n\
             fn h<'a, T>() -> impl Copy + use<'a, T> { 1 }\nfn i() { domain::j(); }";
        assert_eq!(
            names(source),
            [
                (1, "infrastructure_speech".to_owned()),
                (3, "domain".to_owned())
            ]
        );
    }

    // The arrow of a result or of a branch is not the end of a type, and a real one still is.
    #[test]
    fn detects_global_paths_after_an_arrow() {
        for source in [
            "fn f() -> ::infrastructure_speech::T { todo!() }",
            "match x { _ => ::infrastructure_speech::ready() }",
        ] {
            assert_eq!(names(source), one(1, "infrastructure_speech"), "{source}");
        }
        assert_eq!(
            names("let x = <T as Other>::infrastructure_speech::f();"),
            []
        );
    }

    #[test]
    fn detects_extern_crate() {
        assert_eq!(names("extern crate domain;"), one(1, "domain"));
    }

    #[test]
    fn a_raw_identifier_is_not_the_keyword_it_spells() {
        let source = "let r#use = infrastructure_speech::f();";
        assert_eq!(names(source), one(1, "infrastructure_speech"));
        assert_eq!(
            names("use r#infrastructure_speech;"),
            one(1, "infrastructure_speech")
        );
    }

    #[test]
    fn reports_correct_line() {
        assert_eq!(
            names("// x\n\nuse domain::A;\nuse application_layer::B;").len(),
            2
        );
        assert_eq!(names("// x\n\nuse domain::A;")[0].0, 3);
    }

    #[test]
    fn ignores_comments_and_strings() {
        assert_eq!(names("// use domain::Rol;"), []);
        assert_eq!(names("/* use domain::Rol; */"), []);
        assert_eq!(names("/// ver domain::Rol"), []);
        assert_eq!(names(r#"let s = "use domain::Rol;";"#), []);
        assert_eq!(names(r##"let s = r#"domain::Rol"#;"##), []);
    }

    #[test]
    fn ignores_loose_names_that_are_not_paths() {
        assert_eq!(names("let domain = 1;"), []);
        assert_eq!(names("fn f(domain: i32) -> i32 { domain + 1 }"), []);
        assert_eq!(names("x.domain::<T>()"), []);
        assert_eq!(names("let y = domain.campo;"), []);
        assert_eq!(names("use dominio_otro::X;"), []);
        assert_eq!(names("dominios::f()"), []);
    }

    #[test]
    fn ignores_crate_self_and_super_paths() {
        assert_eq!(names("use crate::domain::Rol;"), []);
        assert_eq!(names("use self::domain::Rol;"), []);
        assert_eq!(names("use super::domain::Rol;"), []);
        assert_eq!(names("let x = crate::domain::g();"), []);
        assert_eq!(names("let x = a::b::domain::g();"), []);
    }

    #[test]
    fn ignores_same_named_internal_module_inside_use_tree() {
        // `domain` here is a submodule of `another_item`, not the crate
        assert_eq!(names("use otra::{self, domain::Rol};"), []);
        assert_eq!(names("use otra::domain;"), []);
        assert_eq!(names("use otra::{domain, application_layer};"), []);
    }

    #[test]
    fn continues_path_search_after_use_statement() {
        assert_eq!(
            names("use otra::{self, domain::Rol};\nlet x = application_layer::f();"),
            one(2, "application_layer")
        );
    }

    #[test]
    fn counts_candidates_only() {
        assert_eq!(names("use serde::Serialize; use std::fmt;"), []);
        let tokens = tokenize("use domain::A; use application_layer::B;");
        let only_application = mentions_of_crates(&tokens, |n| n == "application_layer");
        assert_eq!(only_application.len(), 1);
    }

    fn file_item(contents_value: &str) -> FileSource {
        FileSource {
            file_path: "crates/application_layer/src/lib.rs".to_owned(),
            contents_value: contents_value.to_owned(),
            is_root: true,
        }
    }

    fn messages(origin_state: &str, contents_value: &str) -> Vec<String> {
        check_mentions(origin_state, &OWN, &[file_item(contents_value)])
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn naming_allowed_crate_is_valid() {
        assert_eq!(
            messages(
                "startup_layer",
                "use domain::Rol;\nuse application_layer::Caso;"
            ),
            Vec::<String>::new()
        );
    }

    #[test]
    fn forbidden_crate_reports_where_and_why() {
        assert_eq!(
            messages("application_layer", "// nada\nuse infrastructure_speech;"),
            [
                "sobra la dependencia infrastructure_speech en application_layer: la capa aplicacion no \
              puede depender de la capa infraestructura (nombrado en crates/application_layer/src/lib.rs:2)"
            ]
        );
    }

    #[test]
    fn a_forbidden_crate_in_a_condition_is_reported() {
        let found = messages(
            "application_layer",
            "if ::infrastructure_speech::ready() {}",
        );
        assert_eq!(found.len(), 1);
        assert!(found[0].contains("crates/application_layer/src/lib.rs:1"));
    }

    #[test]
    fn crate_can_name_itself() {
        assert_eq!(messages("domain", "use domain::Rol;"), Vec::<String>::new());
    }

    #[test]
    fn test_crates_can_name_any_crate() {
        assert_eq!(
            messages(
                "architecture_tests",
                "use infrastructure_speech;\nuse domain::A;"
            ),
            Vec::<String>::new()
        );
    }

    #[test]
    fn lists_all_mentions() {
        let code = "use infrastructure_speech::A;\nlet x = infrastructure_speech::b();\nuse application_layer::C;";
        assert_eq!(messages("domain", code).len(), 3);
    }

    #[test]
    fn crate_without_layer_triggers_no_architecture_rule() {
        assert_eq!(
            messages("sin_capa", "use domain::Rol;"),
            Vec::<String>::new()
        );
    }
}
