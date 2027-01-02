//! policy for `unsafe`: only `concurrency` and the `ffi_*` crates, and each root with its
//! attributes (decision d23).

use crate::cleaner::clean_up;
use crate::layers::{Layer, layer_of};
use crate::lexicon::{Element, Token, tokenize};
use crate::source_items::FileSource;
use crate::violations::{AttributeRequired, Violation};

/// an inner attribute `#![nivel(lint, ...)]` at crate level or root module level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttributeInternal {
    pub tier: String,
    pub lints: Vec<String>,
    /// it comes from a `cfg_attr`, so some builds may not have it.
    pub is_conditional: bool,
}

impl AttributeInternal {
    #[must_use]
    pub fn is_value(&self, tier: &str, lint: &str) -> bool {
        self.tier == tier && self.lints.iter().any(|own| own == lint)
    }
}

/// `true` if the crate may contain `unsafe`: `concurrency` and the `ffi_*` crates. A crate without
/// a layer is treated as safe.
#[must_use]
pub fn allows_unsafe(object_name: &str) -> bool {
    matches!(layer_of(object_name), Some(Layer::Concurrency | Layer::Ffi))
}

/// lines where the word `unsafe` appears as code. `unsafe_code` does not count: it is another word.
#[must_use]
pub fn lines_with_unsafe(tokens: &[Token]) -> Vec<usize> {
    let mut line_count: Vec<usize> = tokens
        .iter()
        .filter(|token| token.is_keyword("unsafe"))
        .map(|token| token.text_line)
        .collect();
    line_count.dedup();
    line_count
}

/// splits what is between parentheses at its own commas, and not at the ones of what it has inside.
fn parts_of(tokens: &[Token]) -> Vec<&[Token]> {
    let mut depth = 0_usize;
    let commas = tokens.split(|token| {
        let opens = ['(', '[', '{'].iter().any(|sign| token.is_symbol(*sign));
        let closes = [')', ']', '}'].iter().any(|sign| token.is_symbol(*sign));
        depth = (depth + usize::from(opens)).saturating_sub(usize::from(closes));
        depth == 0 && token.is_symbol(',')
    });
    commas.filter(|part| !part.is_empty()).collect()
}

/// the name of a lint, such as `clippy::all`.
fn read_lint(tokens: &[Token]) -> String {
    let words = tokens.iter().map(|token| match &token.element {
        Element::Word(lexical_item) => lexical_item.as_str(),
        Element::TwoPoints => "::",
        Element::Symbol(_) => "",
    });
    words.collect()
}

/// reads `nivel(lint, ...)`, also the ones inside `cfg_attr(condition, ...)`. What no build has is left.
fn read_attribute(tokens: &[Token], is_conditional: bool, attributes: &mut Vec<AttributeInternal>) {
    let [name, open, contents @ .., close] = tokens else {
        return;
    };
    let Element::Word(tier) = &name.element else {
        return;
    };
    if !open.is_symbol('(') || !close.is_symbol(')') {
        return;
    }
    let parts = parts_of(contents);
    if tier != "cfg_attr" {
        attributes.push(AttributeInternal {
            tier: tier.clone(),
            lints: parts.into_iter().map(read_lint).collect(),
            is_conditional,
        });
        return;
    }
    let Some((condition, inner)) = parts.split_first() else {
        return;
    };
    let is_empty = |word| matches!(condition, [name, _, _] if name.is_word(word));
    if is_empty("any") {
        return;
    }
    for part in inner {
        read_attribute(part, is_conditional || !is_empty("all"), attributes);
    }
}

/// inner attributes `#![...]` of the file itself. they come before everything else, so what looks
/// like one later, as in a macro or in a `mod x { #![...] }`, does not protect the file.
#[must_use]
pub fn attributes_internal(tokens: &[Token]) -> Vec<AttributeInternal> {
    let mut attributes = Vec::new();
    let mut start = 0;
    while let [hash, bang, bracket, ..] = &tokens[start..]
        && hash.is_symbol('#')
        && bang.is_symbol('!')
        && bracket.is_symbol('[')
    {
        let end = end_of_attribute(tokens, start + 3);
        read_attribute(&tokens[start + 3..end - 1], false, &mut attributes);
        start = end;
    }
    attributes
}

/// the place after the bracket that closes an attribute, whose contents begin here.
fn end_of_attribute(tokens: &[Token], contents: usize) -> usize {
    let mut depth = 1_usize;
    let mut place = contents;
    while depth > 0
        && let Some(token) = tokens.get(place)
    {
        depth += usize::from(token.is_symbol('['));
        depth -= usize::from(token.is_symbol(']'));
        place += 1;
    }
    place
}

/// `true` if the last attribute that names the lint, which is the one in force, sets that level in every
/// build. One that only some builds have may take the protection away, and never gives it.
fn is_in_force(attributes: &[AttributeInternal], tier: &str, lint: &str) -> bool {
    let names_it = |a: &&AttributeInternal| a.lints.iter().any(|own| own == lint);
    let same_level = |a: &&AttributeInternal| a.is_conditional && a.is_value(tier, lint);
    let mut last = attributes
        .iter()
        .rev()
        .filter(names_it)
        .skip_while(same_level);
    last.next()
        .is_some_and(|a| !a.is_conditional && a.is_value(tier, lint))
}

/// attributes each root must have, depending on whether it may or may not have `unsafe`.
fn attributes_required(
    object_name: &str,
) -> &'static [(AttributeRequired, &'static str, &'static str)] {
    const WITH_UNSAFE: [(AttributeRequired, &str, &str); 2] = [
        (AttributeRequired::AllowUnsafeCode, "allow", "unsafe_code"),
        (
            AttributeRequired::DenyUnsafeOpEnUnsafeFn,
            "deny",
            "unsafe_op_in_unsafe_fn",
        ),
    ];
    const SAFE: [(AttributeRequired, &str, &str); 1] =
        [(AttributeRequired::ForbidUnsafeCode, "forbid", "unsafe_code")];
    if allows_unsafe(object_name) {
        &WITH_UNSAFE
    } else {
        &SAFE
    }
}

/// checks the files of a crate: no `unsafe` word in the safe ones, and the required attributes in
/// each root. Everything is searched in code already cleaned of comments and strings.
#[must_use]
pub fn check_unsafe(origin_state: &str, files: &[FileSource]) -> Vec<Violation> {
    let can_have_unsafe = allows_unsafe(origin_state);
    let mut violations = Vec::new();
    for file_item in files {
        let tokens = tokenize(&clean_up(&file_item.contents_value));
        if !can_have_unsafe {
            violations.extend(lines_with_unsafe(&tokens).into_iter().map(|text_line| {
                Violation::UnsafeInCrateSafe {
                    object_name: origin_state.to_owned(),
                    file_path: file_item.file_path.clone(),
                    text_line,
                }
            }));
        }
        if file_item.is_root {
            let present_items = attributes_internal(&tokens);
            violations.extend(
                attributes_required(origin_state)
                    .iter()
                    .filter(|(_, tier, lint)| !is_in_force(&present_items, tier, lint))
                    .map(|(attribute_field, _, _)| Violation::MissingAttribute {
                        object_name: origin_state.to_owned(),
                        file_path: file_item.file_path.clone(),
                        attribute_field: *attribute_field,
                    }),
            );
        }
    }
    violations.sort();
    violations.dedup();
    violations
}

#[cfg(test)]
mod test_suite {
    use super::*;

    fn root(contents_value: &str) -> FileSource {
        file_item("crates/x/src/lib.rs", contents_value, true)
    }

    fn file_item(path: &str, contents_value: &str, is_root: bool) -> FileSource {
        FileSource {
            file_path: path.to_owned(),
            contents_value: contents_value.to_owned(),
            is_root,
        }
    }

    fn messages(origin_state: &str, files: &[FileSource]) -> Vec<String> {
        check_unsafe(origin_state, files)
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    fn line_count(source_code: &str) -> Vec<usize> {
        lines_with_unsafe(&tokenize(&clean_up(source_code)))
    }

    const SAFE: &str = "#![forbid(unsafe_code)]\npub fn f() {}\n";
    const WITH_UNSAFE: &str =
        "#![allow(unsafe_code)]\n#![deny(unsafe_op_in_unsafe_fn)]\npub fn f() {}\n";

    #[test]
    fn unsafe_is_allowed_only_in_concurrency_and_ffi() {
        for object_name in ["concurrency", "ffi_linux", "ffi_alsa", "ffi_onnxruntime"] {
            assert!(allows_unsafe(object_name), "{object_name}");
        }
        for object_name in [
            "domain",
            "messages",
            "application_layer",
            "infrastructure_dbus",
            "startup_layer",
            "keyboard_capture",
            "latency_benchmark",
            "interface_generator",
            "architecture_tests",
            "end_to_end_tests",
            "sin_capa",
        ] {
            assert!(!allows_unsafe(object_name), "{object_name}");
        }
    }

    #[test]
    fn finds_unsafe_code_in_all_forms() {
        assert_eq!(line_count("fn f() { unsafe { g() } }"), [1]);
        // a name that is written like the keyword is not one
        assert_eq!(
            line_count("fn f() { let r#unsafe = 1;\n unsafe { g() } }"),
            [2]
        );
        assert_eq!(line_count("\n\nunsafe fn f() {}"), [3]);
        assert_eq!(line_count("unsafe impl Send for X {}"), [1]);
        assert_eq!(line_count("unsafe extern \"C\" { fn f(); }"), [1]);
        assert_eq!(line_count("unsafe trait T {}"), [1]);
    }

    #[test]
    fn unsafe_code_and_unsafe_op_in_unsafe_fn_do_not_match_keyword() {
        assert_eq!(line_count("#![forbid(unsafe_code)]"), Vec::<usize>::new());
        assert_eq!(
            line_count("#![deny(unsafe_op_in_unsafe_fn)]"),
            Vec::<usize>::new()
        );
        assert_eq!(
            line_count("#[allow(unsafe_code)] fn f() {}"),
            Vec::<usize>::new()
        );
        assert_eq!(
            line_count("let no_unsafe = 1; let unsafe2 = 2;"),
            Vec::<usize>::new()
        );
    }

    #[test]
    fn unsafe_in_comments_and_strings_is_ignored() {
        assert_eq!(line_count("// unsafe"), Vec::<usize>::new());
        assert_eq!(
            line_count("/// unsafe en la documentación"),
            Vec::<usize>::new()
        );
        assert_eq!(
            line_count("/* unsafe /* anidado unsafe */ */"),
            Vec::<usize>::new()
        );
        assert_eq!(line_count(r#"let s = "unsafe";"#), Vec::<usize>::new());
        assert_eq!(
            line_count(r##"let s = r#"un "unsafe" crudo"#;"##),
            Vec::<usize>::new()
        );
        assert_eq!(line_count("let c = 'u';"), Vec::<usize>::new());
    }

    #[test]
    fn reports_two_unsafe_blocks_on_same_line_once() {
        assert_eq!(line_count("unsafe { unsafe { } }"), [1]);
    }

    #[test]
    fn correct_safe_crate_has_no_violations() {
        assert_eq!(messages("domain", &[root(SAFE)]), Vec::<String>::new());
    }

    #[test]
    fn valid_unsafe_crate_has_no_violations() {
        assert_eq!(
            messages(
                "ffi_linux",
                &[root(&format!("{WITH_UNSAFE}// SAFETY: x\nunsafe {{}}\n"))]
            ),
            Vec::<String>::new()
        );
        assert_eq!(
            messages("concurrency", &[root(WITH_UNSAFE)]),
            Vec::<String>::new()
        );
    }

    #[test]
    fn unsafe_in_safe_crate_reports_path_and_line() {
        let source_code = format!("{SAFE}unsafe {{}}\n");
        assert_eq!(
            messages("domain", &[root(&source_code)]),
            [
                "sobra la palabra unsafe en domain (crates/x/src/lib.rs:3): solo concurrencia y los \
              crates ffi_* pueden contener código unsafe"
            ]
        );
    }

    #[test]
    fn unsafe_is_checked_in_nested_files_and_tests_too() {
        let files = [
            root(SAFE),
            file_item("crates/x/src/interno.rs", "fn f() { unsafe {} }", false),
            file_item("crates/x/tests/t.rs", "\n\nunsafe fn g() {}", false),
        ];
        let issues = messages("messages", &files);
        assert_eq!(issues.len(), 2);
        assert!(issues[0].contains("crates/x/src/interno.rs:1"));
        assert!(issues[1].contains("crates/x/tests/t.rs:3"));
    }

    #[test]
    fn safe_crate_requires_forbid_unsafe() {
        assert_eq!(
            messages("messages", &[root("pub fn f() {}")]),
            [
                "falta #![forbid(unsafe_code)] en crates/x/src/lib.rs: el crate messages no puede \
              tener código unsafe"
            ]
        );
    }

    #[test]
    fn deny_and_allow_cannot_override_forbid_in_safe_crate() {
        assert_eq!(
            messages("domain", &[root("#![deny(unsafe_code)]")]).len(),
            1
        );
        assert_eq!(
            messages("domain", &[root("#![allow(unsafe_code)]")]).len(),
            1
        );
        assert_eq!(
            messages("domain", &[root("#![forbid(missing_docs)]")]).len(),
            1
        );
    }

    #[test]
    fn commented_or_string_attribute_is_not_counted() {
        assert_eq!(
            messages("domain", &[root("// #![forbid(unsafe_code)]")]).len(),
            1
        );
        assert_eq!(
            messages("domain", &[root("/* #![forbid(unsafe_code)] */")]).len(),
            1
        );
        assert_eq!(
            messages(
                "domain",
                &[root(r##"const A: &str = "#![forbid(unsafe_code)]";"##)]
            )
            .len(),
            1
        );
    }

    #[test]
    fn module_attribute_does_not_count_as_crate_attribute() {
        let source_code = "mod interno {\n    #![forbid(unsafe_code)]\n}\n";
        assert_eq!(messages("domain", &[root(source_code)]).len(), 1);
    }

    // The words of a macro protect nothing, whatever its brackets are.
    #[test]
    fn an_attribute_inside_a_macro_is_not_counted() {
        for source in [
            "pub const A: &str = stringify!(#![forbid(unsafe_code)]);",
            "pub const A: &str = stringify![#![forbid(unsafe_code)]];",
        ] {
            assert_eq!(messages("domain", &[root(source)]).len(), 1);
        }
        let header = "#![doc = \"a[0]\"]\n#![cfg_attr(test, allow(x))]\n#![forbid(unsafe_code)]\n";
        assert_eq!(messages("domain", &[root(header)]).len(), 0);
    }

    #[test]
    fn external_attribute_is_not_counted() {
        assert_eq!(
            messages("domain", &[root("#[forbid(unsafe_code)]\nmod a {}")]).len(),
            1
        );
    }

    #[test]
    fn accepts_multiple_lints_in_one_spaced_attribute() {
        let source_code = "#! [ forbid ( clippy::all , unsafe_code ) ]";
        assert_eq!(
            messages("domain", &[root(source_code)]),
            Vec::<String>::new()
        );
    }

    #[test]
    fn unsafe_crate_requires_allow() {
        assert_eq!(
            messages("ffi_linux", &[root("#![deny(unsafe_op_in_unsafe_fn)]")]),
            [
                "falta #![allow(unsafe_code)] en crates/x/src/lib.rs: el crate ffi_linux es de los \
              que pueden tener unsafe y debe declararlo"
            ]
        );
    }

    #[test]
    fn unsafe_crate_requires_deny() {
        assert_eq!(
            messages("concurrency", &[root("#![allow(unsafe_code)]")]),
            [
                "falta #![deny(unsafe_op_in_unsafe_fn)] en crates/x/src/lib.rs: en el crate \
              concurrency cada operación unsafe dentro de una función unsafe necesita su propio bloque"
            ]
        );
    }

    #[test]
    fn both_missing_items_are_reported_in_unsafe_crate() {
        assert_eq!(messages("ffi_alsa", &[root("pub fn f() {}")]).len(), 2);
    }

    #[test]
    fn unsafe_crate_does_not_require_forbid() {
        // and a forbid in an exception would not even compile with unsafe inside
        assert_eq!(
            messages("ffi_linux", &[root("#![forbid(unsafe_code)]")]).len(),
            2
        );
    }

    #[test]
    fn nonroot_files_do_not_need_attributes() {
        let files = [
            root(SAFE),
            file_item("crates/x/src/otro.rs", "pub fn g() {}", false),
        ];
        assert_eq!(messages("domain", &files), Vec::<String>::new());
    }

    #[test]
    fn each_root_requires_its_own_attributes() {
        let files = [
            file_item("crates/x/src/lib.rs", SAFE, true),
            file_item("crates/x/src/main.rs", "fn main() {}", true),
        ];
        let issues = messages("startup_layer", &files);
        assert_eq!(issues.len(), 1);
        assert!(issues[0].contains("crates/x/src/main.rs"));
    }

    #[test]
    fn reads_level_and_lints_from_internal_attributes() {
        let tokens = tokenize(&clean_up(
            "#![allow(unsafe_code)]\n#![warn(clippy::pedantic, missing_docs)]\nfn f() { }",
        ));
        assert_eq!(
            attributes_internal(&tokens),
            [
                AttributeInternal {
                    tier: "allow".to_owned(),
                    lints: vec!["unsafe_code".to_owned()],
                    is_conditional: false,
                },
                AttributeInternal {
                    tier: "warn".to_owned(),
                    lints: vec!["clippy::pedantic".to_owned(), "missing_docs".to_owned()],
                    is_conditional: false,
                },
            ]
        );
    }

    #[test]
    fn a_later_attribute_that_lowers_the_protection_is_reported() {
        let files = [root(WITH_UNSAFE)];
        assert_eq!(check_unsafe("concurrency", &files), []);
        let lowered = format!("#![allow(unsafe_op_in_unsafe_fn)]\n{WITH_UNSAFE}");
        assert_eq!(check_unsafe("concurrency", &[root(&lowered)]), []);
        let lowered = WITH_UNSAFE.replace("pub fn", "#![allow(unsafe_op_in_unsafe_fn)]\npub fn");
        assert!(matches!(
            check_unsafe("concurrency", &[root(&lowered)])[..],
            [Violation::MissingAttribute {
                attribute_field: AttributeRequired::DenyUnsafeOpEnUnsafeFn,
                ..
            }]
        ));
    }

    // A change that only some builds have may also leave them without the protection.
    #[test]
    fn a_conditional_attribute_may_lower_the_protection() {
        let lint = "unsafe_op_in_unsafe_fn";
        for (attribute, is_protected) in [
            (format!("cfg_attr(all(), allow({lint}))"), false),
            (format!("cfg_attr(any(), allow({lint}))"), true),
            (
                format!("cfg_attr(test, allow(dead_code), warn({lint}))"),
                false,
            ),
            (
                format!("cfg_attr(all(), cfg_attr(not(any(a, b)), allow({lint})))"),
                false,
            ),
            (format!("cfg_attr(test, deny({lint}))"), true),
            ("cfg_attr(test, allow(dead_code))".to_owned(), true),
        ] {
            let source = WITH_UNSAFE.replace("pub fn", &format!("#![{attribute}]\npub fn"));
            let found = check_unsafe("concurrency", &[root(&source)]);
            assert_eq!(found.is_empty(), is_protected, "{attribute}");
        }
        // what only some builds have protects nobody else
        let source = format!("#![allow(unsafe_code)]\n#![cfg_attr(test, deny({lint}))]\n");
        assert_eq!(check_unsafe("concurrency", &[root(&source)]).len(), 1);
    }
}
