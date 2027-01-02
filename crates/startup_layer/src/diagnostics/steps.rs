//! Steps that may take long, one after another until the end comes.

use std::error::Error;

/// Takes the steps one after another until one fails or the end comes, and tells whether all of them were
/// taken. An application that does not answer costs its whole deadline, and the rest are not asked.
pub(super) fn each_until_the_end<T>(
    steps: impl IntoIterator<Item = T>,
    mut is_over: impl FnMut() -> Result<bool, Box<dyn Error>>,
    mut take: impl FnMut(T) -> Result<(), Box<dyn Error>>,
) -> Result<bool, Box<dyn Error>> {
    for step in steps {
        if is_over()? {
            return Ok(false);
        }
        take(step)?;
    }
    Ok(!is_over()?)
}

#[cfg(test)]
mod test_suite {
    use std::cell::Cell;

    use super::*;

    // The end comes while one of them is taken, so the next one never is.
    #[test]
    fn no_step_is_taken_after_the_end() {
        for (end_at, expected, is_whole) in [(1, 1, false), (3, 3, false), (9, 3, true)] {
            let taken = Cell::new(0);
            let outcome = each_until_the_end(
                ["first", "second", "third"],
                || Ok(taken.get() >= end_at),
                |_| {
                    taken.set(taken.get() + 1);
                    Ok(())
                },
            );
            assert_eq!(outcome.unwrap(), is_whole);
            assert_eq!(taken.get(), expected);
        }
    }
}
