//! Counts real tokens, without interpreting spaces inside a literal.
use proc_macro2::{TokenStream, TokenTree};

pub fn count(tokens: TokenStream) -> usize {
    tokens
        .into_iter()
        .map(|token| match token {
            TokenTree::Group(group) => 2 + count(group.stream()),
            _ => 1,
        })
        .sum()
}
