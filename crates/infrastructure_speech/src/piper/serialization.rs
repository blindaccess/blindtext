//! Converts phonemes already produced by eSpeak into Piper's identifier tensor.

use super::{ConfigurationPiper, END_PIPER, PADDING_PIPER, START_PIPER};

/// Reason a full sequence could not be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ErrorEncodingPiper {
    /// An empty sequence is not sent to the engine.
    #[error("piper.sin_fonemas")]
    WithoutPhonemes,
    /// The caller's tensor was not large enough for the sequence.
    #[error("piper.tensor_insuficiente")]
    DestinationInsufficient { necessary_items: usize },
    /// The number of identifiers exceeds what can be represented.
    #[error("piper.longitud_fuera_de_rango")]
    LengthOutsideOfRange,
}

impl ConfigurationPiper {
    /// Writes the identifiers into a tensor prepared by the caller, without allocating memory. It
    /// opens with start and padding, inserts padding after each phoneme and ends with end.
    ///
    /// # Errors
    /// Rejects inputs without any voice symbol, and short destinations without writing any tensor
    /// samples. An unknown or reserved symbol is skipped, as Piper does. Once the length is
    /// returned, the destination's suffix stays intact.
    pub fn write_ids(
        &self,
        phonemes: &str,
        destination: &mut [i64],
    ) -> Result<usize, ErrorEncodingPiper> {
        let necessary_items = self.amount_ids(phonemes)?;
        let Some(destination) = destination.get_mut(..necessary_items) else {
            return Err(ErrorEncodingPiper::DestinationInsufficient { necessary_items });
        };
        let message_body = self
            .sounds(phonemes)
            .flat_map(|ids| ids.iter().copied().chain([PADDING_PIPER]));
        let ids = [START_PIPER, PADDING_PIPER]
            .into_iter()
            .chain(message_body)
            .chain([END_PIPER]);
        for (slot_index, id) in destination.iter_mut().zip(ids) {
            *slot_index = id;
        }
        Ok(necessary_items)
    }

    /// Checks the phonemes and counts the identifiers needed, including the markers.
    ///
    /// # Errors
    /// Rejects sequences without any model symbol or with a length that cannot be represented.
    pub fn amount_ids(&self, phonemes: &str) -> Result<usize, ErrorEncodingPiper> {
        let mut total = 0_usize;
        for ids in self.sounds(phonemes) {
            total = total
                .checked_add(ids.len() + 1)
                .ok_or(ErrorEncodingPiper::LengthOutsideOfRange)?;
        }
        if total == 0 {
            return Err(ErrorEncodingPiper::WithoutPhonemes);
        }
        total
            .checked_add(3)
            .ok_or(ErrorEncodingPiper::LengthOutsideOfRange)
    }

    // The identifiers of each sound. What the voice does not know is skipped, as Piper does.
    fn sounds<'a>(&'a self, phonemes: &'a str) -> impl Iterator<Item = &'a [i64]> {
        let mut rest = phonemes;
        let symbols = std::iter::from_fn(move || {
            let (symbol, following) = rest.split_at(self.length_of_symbol(rest)?);
            rest = following;
            Some(symbol)
        });
        // the marks of the sequence are not sounds
        symbols
            .filter(|symbol| !matches!(*symbol, "^" | "$" | "_"))
            .filter_map(|symbol| self.ids(symbol))
    }

    // The bytes of the first symbol: the longest cluster that starts here, or one scalar.
    pub(crate) fn length_of_symbol(&self, phonemes: &str) -> Option<usize> {
        let cluster = self
            .clusters
            .iter()
            .find(|cluster| phonemes.starts_with(*cluster));
        cluster
            .map(String::len)
            .or_else(|| phonemes.chars().next().map(char::len_utf8))
    }
}
