//! Counts real tokens, without interpreting spaces inside a literal.
use proc_macro2::{TokenStream, TokenTree};

pub fn cantidad(tokens: TokenStream) -> usize {
    tokens
        .into_iter()
        .map(|token| match token {
            TokenTree::Group(grupo) => 2 + cantidad(grupo.stream()),
            _ => 1,
        })
        .sum()
}
