//! Divides a long text, so its voice starts without waiting for the end.

/// Bytes of IPA that sound for about three seconds, enough to prepare the next piece.
const SHORTEST: usize = 64;
/// A longer first sentence starts with its first clauses, to be heard soon.
const FIRST: usize = 256;
/// Any longer sentence, of about 25 seconds, is divided between clauses or words.
const LONGEST: usize = 512;

/// The pieces of an adapted IPA, in order and without losing anything. `symbol` gives the bytes of
/// the first sound of a text, which no piece divides.
pub(crate) fn pieces(
    mut ipa: &str,
    symbol: impl Fn(&str) -> Option<usize>,
) -> impl Iterator<Item = &str> {
    let mut limit = FIRST;
    std::iter::from_fn(move || {
        let (piece, rest) = ipa.split_at(length_of_piece(ipa, limit, &symbol));
        (ipa, limit) = (rest, LONGEST);
        (!piece.is_empty()).then_some(piece)
    })
}

// One sentence, with its neighbours if they are short.
fn length_of_piece(ipa: &str, limit: usize, symbol: &impl Fn(&str) -> Option<usize>) -> usize {
    let end = ipa
        .match_indices(['.', '?', '!'])
        .map(|(mark, _)| mark + 1)
        .find(|&end| end >= SHORTEST)
        .filter(|&end| ipa.len() - end >= SHORTEST)
        .unwrap_or(ipa.len());
    if end <= limit {
        return end;
    }
    last_clause(ipa, limit)
        .or((end <= LONGEST).then_some(end))
        .unwrap_or_else(|| last_word(ipa, symbol))
}

// Up to the last clause that fits.
fn last_clause(ipa: &str, limit: usize) -> Option<usize> {
    let window = &ipa[..ipa.floor_char_boundary(limit)];
    window
        .rmatch_indices(' ')
        .find(|&(space, _)| space >= SHORTEST && window[..space].ends_with([',', ';', ':']))
        .map(|(space, _)| space + 1)
}

// Up to the last word that fits, or part of a word that is too long.
fn last_word(ipa: &str, symbol: &impl Fn(&str) -> Option<usize>) -> usize {
    let limit = ipa.floor_char_boundary(LONGEST);
    if let Some(space) = ipa[..limit].rfind(' ') {
        return space + 1;
    }
    let mut end = 0;
    while let Some(next) = symbol(&ipa[end..]).map(|length| end + length)
        && next <= limit
    {
        end = next;
    }
    if end == 0 { limit } else { end }
}

#[cfg(test)]
mod test_suite {
    use super::{FIRST, LONGEST, SHORTEST, pieces};

    // A voice where each letter is a sound.
    fn one_letter(ipa: &str) -> Option<usize> {
        ipa.chars().next().map(char::len_utf8)
    }

    // The sound of two letters stays whole when a word without spaces is divided.
    #[test]
    fn a_sound_of_two_letters_is_not_divided() {
        let word = "b".repeat(LONGEST - 1) + "aibb";
        let cluster = |ipa: &str| {
            ipa.starts_with("ai")
                .then_some(2)
                .or_else(|| one_letter(ipa))
        };
        let divided: Vec<_> = pieces(&word, cluster).collect();
        assert_eq!(divided, [&word[..LONGEST - 1], "aibb"]);
        assert!(divide(&word)[0].ends_with("ba"));
    }

    // Divides a text and checks that nothing is lost.
    fn divide(ipa: &str) -> Vec<&str> {
        let divided: Vec<_> = pieces(ipa, one_letter).collect();
        assert_eq!(divided.concat(), ipa);
        assert!(divided.iter().all(|piece| piece.len() <= LONGEST));
        divided
    }

    #[test]
    fn each_long_sentence_is_a_piece() {
        let sentence = |mark| format!("{}{mark}", "ˈola ".repeat(20));
        let (statement, question) = (sentence('.'), sentence('?'));
        let text = [statement.as_str(), &question, &statement].concat();
        assert_eq!(divide(&text), [&statement, &question, &statement]);
    }

    // A usual phrase is not divided, and a short end is not left alone.
    #[test]
    fn short_sentences_stay_together() {
        assert_eq!(divide("ˈola. sˈi. nˈo.").len(), 1);
        let sentence = "ˈola ".repeat(20) + ".";
        assert_eq!(divide(&(sentence.clone() + "sˈi.")).len(), 1);
        let text = format!("sˈi.{sentence}{sentence}");
        assert_eq!(divide(&text), [format!("sˈi.{sentence}"), sentence]);
        assert_eq!(divide(""), [""; 0]);
    }

    // Only the first sentence of a text has to be heard soon.
    #[test]
    fn a_long_first_sentence_starts_with_its_clauses() {
        let clause = "ˈola ".repeat(20).trim_end().to_owned() + ", ";
        let sentence = clause.repeat(4) + ".";
        let text = sentence.repeat(2);
        let divided = divide(&text);
        assert_eq!(divided[0], clause.repeat(FIRST / clause.len()));
        assert_eq!(divided.last(), Some(&sentence.as_str()));
        let without_clauses = "ˈola ".repeat(60) + ".";
        assert_eq!(divide(&without_clauses).len(), 1);
    }

    // The clauses come first, then the words, and a text without spaces is divided anyway.
    #[test]
    fn a_sentence_without_end_is_divided() {
        let clause = "ˈola ".repeat(30).trim_end().to_owned() + ", ";
        for piece in divide(&clause.repeat(9)) {
            assert!(piece.ends_with(", ") && piece.len() > SHORTEST);
        }
        let words = "palˈabɾa ".repeat(200);
        assert!(divide(&words).iter().all(|piece| piece.ends_with(' ')));
        assert_eq!(divide(&"ñ".repeat(LONGEST)).len(), 2);
    }
}
