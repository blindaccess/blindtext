//! The modules that a file declares and leaves in another file, with the places where they may be.

use std::path::{Path, PathBuf};

use crate::cleaner::clean_up;

/// A `mod name;`, with the path that its attribute gives and the modules with a body that hold it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalModule {
    pub name: String,
    pub path: Option<String>,
    pub inside: Vec<String>,
}

impl ExternalModule {
    /// The files where it may be. The caller takes the ones that exist.
    #[must_use]
    pub fn files_from(&self, file: &Path) -> Vec<PathBuf> {
        let Some(folder) = file.parent() else {
            return Vec::new();
        };
        let inside: PathBuf = self.inside.iter().collect();
        // a file that is not `mod.rs` may have the folder of its own name, and then it is not beside it
        let own = file.with_extension("");
        let folders = [folder.join(&inside), own.join(&inside)];
        match &self.path {
            Some(path) if self.inside.is_empty() => vec![folder.join(path)],
            Some(path) => folders.iter().map(|folder| folder.join(path)).collect(),
            None => folders
                .iter()
                .flat_map(|folder| {
                    let name = folder.join(&self.name);
                    [name.with_extension("rs"), name.join("mod.rs")]
                })
                .collect(),
        }
    }
}

/// The source and the same source without comments or literals, character by character.
struct Scan {
    whole: Vec<char>,
    code: Vec<char>,
    at: usize,
}

impl Scan {
    fn skip_spaces(&mut self) {
        while self.code.get(self.at).is_some_and(|c| c.is_whitespace()) {
            self.at += 1;
        }
    }

    /// The word that starts here, without the mark of a raw one; empty when there is none.
    fn word(&mut self) -> (String, bool) {
        let is_raw = self.code[self.at..].starts_with(&['r', '#']);
        self.at += if is_raw { 2 } else { 0 };
        let rest = &self.code[self.at..];
        let length = rest.iter().take_while(|c| is_of_word(**c)).count();
        let word = rest[..length].iter().collect();
        self.at += length;
        (word, is_raw)
    }

    /// Passes an attribute, from its `#`, and gives its path if it is the one of a module.
    fn attribute(&mut self) -> Option<String> {
        let start = self.at;
        let mut depth = 0_usize;
        while let Some(character) = self.code.get(self.at) {
            self.at += 1;
            match character {
                '[' => depth += 1,
                ']' if depth <= 1 => break,
                ']' => depth -= 1,
                _ => {}
            }
        }
        (start..self.at).find_map(|place| self.path_at(place))
    }

    /// The text of `path = "..."`, if it is written in this place of an attribute.
    fn path_at(&self, place: usize) -> Option<String> {
        let word = ['p', 'a', 't', 'h'];
        let is_start = place
            .checked_sub(1)
            .is_some_and(|i| !is_of_word(self.code[i]));
        if !is_start || !self.code[place..].starts_with(&word) {
            return None;
        }
        let rest: String = self.whole[place + word.len()..].iter().collect();
        let value = rest.trim_start().strip_prefix('=')?.trim_start();
        value
            .strip_prefix('"')?
            .split_once('"')
            .map(|(path, _)| path.to_owned())
    }
}

fn is_of_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl Scan {
    // Read what comes after `mod`: a module of another file, or the beginning of one with a body.
    fn module(
        &mut self,
        open: &mut Vec<Option<String>>,
        path: &mut Option<String>,
    ) -> Option<ExternalModule> {
        self.skip_spaces();
        let (name, _) = self.word();
        self.skip_spaces();
        match self.code.get(self.at) {
            Some(';') => Some(ExternalModule {
                name,
                path: path.take(),
                inside: open.iter().flatten().cloned().collect(),
            }),
            Some('{') => {
                // its path changes the folder of what it holds
                open.push(Some(path.take().unwrap_or(name)));
                self.at += 1;
                None
            }
            _ => None,
        }
    }
}

// Tell whether a word may go between the path of a module and its `mod`.
fn is_visibility(word: &str) -> bool {
    matches!(word, "pub" | "crate" | "super" | "in" | "self")
}

/// Finds them in a source. What a comment or a text says is not a declaration.
#[must_use]
pub fn external_modules(source: &str) -> Vec<ExternalModule> {
    let mut scan = Scan {
        whole: source.chars().collect(),
        code: clean_up(source).chars().collect(),
        at: 0,
    };
    let mut found = Vec::new();
    // the modules with a body that are open, and `None` for any other block
    let mut open: Vec<Option<String>> = Vec::new();
    let mut path = None;
    while let Some(character) = scan.code.get(scan.at).copied() {
        match character {
            '#' => path = scan.attribute().or(path),
            '{' => {
                open.push(None);
                scan.at += 1;
            }
            '}' => {
                open.pop();
                scan.at += 1;
            }
            _ if is_of_word(character) => {
                let (word, is_raw) = scan.word();
                if !is_raw && word == "mod" {
                    found.extend(scan.module(&mut open, &mut path));
                } else {
                    path = path.filter(|_| is_visibility(&word));
                }
            }
            _ => scan.at += 1,
        }
    }
    found
}

#[cfg(test)]
mod test_suite {
    use super::*;

    fn module(name: &str, path: Option<&str>, inside: &[&str]) -> ExternalModule {
        ExternalModule {
            name: name.to_owned(),
            path: path.map(str::to_owned),
            inside: inside.iter().map(|name| (*name).to_owned()).collect(),
        }
    }

    #[test]
    fn only_real_declarations_are_found() {
        let source = "// path = \"../notes.txt\" mod none;\n\
             const TEXT: &str = \"#[path = \\\"x.rs\\\"] mod text;\";\n\
             #[path = \"../a.rs\"]\npub(crate) mod a;\nmod b;\n\
             #[cfg(test)] #[path = \"c.rs\"] mod c;\n\
             mod d { mod e; fn f() { let r#mod = 1; } }\n\
             #[cfg_attr(test, path = \"g.rs\")] mod g;\nfn path() {}\nmod h;";
        assert_eq!(
            external_modules(source),
            [
                module("a", Some("../a.rs"), &[]),
                module("b", None, &[]),
                module("c", Some("c.rs"), &[]),
                module("e", None, &["d"]),
                module("g", Some("g.rs"), &[]),
                module("h", None, &[]),
            ]
        );
    }

    #[test]
    fn the_places_of_a_module_follow_its_file() {
        let places = |module: &ExternalModule| module.files_from(Path::new("shared/helper.rs"));
        let own = places(&module("a", Some("../a.rs"), &[]));
        assert_eq!(own, [Path::new("shared/../a.rs")]);
        let other = places(&module("other", None, &["in"]));
        assert!(other.contains(&PathBuf::from("shared/in/other.rs")));
        assert!(other.contains(&PathBuf::from("shared/helper/in/other/mod.rs")));
    }
}
