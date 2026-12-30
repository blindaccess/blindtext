//! The clauses of a long text, in rounds whose phonemes fit in their place.

use std::ops::ControlFlow;

use super::{ErrorPiperEngine, IPA_MAX};

/// The phonemes of one round. The clauses of the rounds before were already said.
pub(super) struct Round<'a> {
    ipa: &'a mut String,
    /// The first clause that is still to be said.
    first: usize,
    seen: usize,
}

impl<'a> Round<'a> {
    /// Starts a round without phonemes.
    pub(super) fn new(ipa: &'a mut String, first: usize) -> Self {
        ipa.clear();
        Self {
            ipa,
            first,
            seen: 0,
        }
    }

    /// Takes the next clause of the text. One that does not fit is the first of the next round, and one
    /// that never fits is a failure, because what comes after it would not be said either.
    pub(super) fn take<'c>(
        &mut self,
        adapt: impl FnOnce() -> Result<&'c str, ErrorPiperEngine>,
    ) -> ControlFlow<Result<usize, ErrorPiperEngine>> {
        let place = self.seen;
        self.seen += 1;
        if place < self.first {
            return ControlFlow::Continue(());
        }
        let clause = match adapt() {
            Ok(clause) => clause,
            Err(error) => return ControlFlow::Break(Err(error)),
        };
        if self.ipa.len().saturating_add(clause.len()) <= IPA_MAX {
            self.ipa.push_str(clause);
            return ControlFlow::Continue(());
        }
        ControlFlow::Break(if self.ipa.is_empty() {
            Err(ErrorPiperEngine::Clause)
        } else {
            Ok(place)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Read a text of these clauses until its end, and give the clauses of each round.
    fn read(clauses: &[String]) -> Result<Vec<String>, ErrorPiperEngine> {
        let mut rounds = Vec::new();
        let mut first = 0;
        loop {
            let mut ipa = String::new();
            let mut round = Round::new(&mut ipa, first);
            let end = clauses
                .iter()
                .try_for_each(|clause| round.take(|| Ok(clause)));
            rounds.push(ipa);
            match end {
                ControlFlow::Continue(()) => return Ok(rounds),
                ControlFlow::Break(next) => first = next?,
            }
        }
    }

    // Two clauses that only fit apart do not leave out the word that comes after them.
    #[test]
    fn a_long_text_is_read_whole() {
        let long = |letter: &str| letter.repeat(9_000);
        let clauses = [long("a"), long("b"), "fin".to_owned()];
        let rounds = read(&clauses).unwrap();
        assert_eq!(rounds, [long("a"), format!("{}fin", long("b"))]);
        assert_eq!(read(&["si".to_owned()]).unwrap(), ["si"]);
        assert_eq!(read(&[]).unwrap(), [""]);
    }

    // What fits exactly goes in, and a clause with no room at all fails instead of being left out.
    #[test]
    fn a_clause_that_never_fits_is_a_failure() {
        let exact = ["é".to_owned(), "a".repeat(IPA_MAX - 2)];
        assert_eq!(read(&exact).unwrap().len(), 1);
        let endless = ["a".to_owned(), "a".repeat(IPA_MAX + 1)];
        assert!(matches!(read(&endless), Err(ErrorPiperEngine::Clause)));
    }
}
