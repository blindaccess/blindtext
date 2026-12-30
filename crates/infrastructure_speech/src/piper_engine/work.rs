//! Daniela engine synthesis: phonemes, encoding and chunked decoding.
//!
//! All of this runs on the worker thread. It receives the text already copied, phonemizes it with
//! eSpeak clause by clause, encodes it and writes the PCM to the shared ring while the order's
//! generation remains current.

mod blocks;
mod cache;
mod cancellation;
mod clips;
mod hints;
mod loading;
mod pcm_settings;
mod publishing;
mod round;
pub(super) mod run;
#[cfg(test)]
mod test_suite;

use std::ffi::CStr;
use std::ops::ControlFlow;
use std::sync::atomic::AtomicU64;

use crate::piper::{
    AreaEncodingPiper, ConfigurationPiper, DecoderPiper, EncoderPiper, ErrorEncoderPiper,
    FactorSpeedPiper, PacePiper, StreamSegmentsPiper, adapt_in, pieces,
};

use super::pcm::WriterPcm;
use super::replacement::Replaced;
use super::tone_pcm::Publisher as _;
use super::{ErrorPiperEngine, IPA_MAX, ModelsDaniela, Order, RETRY};
use blocks::wake_consumer;
pub(super) use cache::TEXT_MAX as CACHED_TEXT_MAX;
use pcm_settings::{Destination, Setting};
use round::Round;

/// What the thread shares with each turn: the PCM ring, the generation and the flags.
pub(super) struct StateThread<'a> {
    pub(super) pcm: &'a mut WriterPcm,
    pub(super) generations: &'a concurrency::CounterGeneration,
    pub(super) replaced: &'a Replaced,
    /// The order in progress, or zero for a phrase in advance.
    pub(super) serving: u64,
    pub(super) processed_item: &'a AtomicU64,
    /// The thread that waits for PCM; it is woken when publishing.
    pub(super) consumer: &'a std::sync::OnceLock<std::thread::Thread>,
    pub(super) closed_item: &'a std::sync::atomic::AtomicBool,
}

impl StateThread<'_> {
    /// Whether nothing has cut or replaced the order in progress.
    pub(super) fn is_wanted(&self, mark: concurrency::MarkGeneration) -> bool {
        self.generations.is_current_item(mark) && !self.replaced.drops(self.serving)
    }

    /// The same state for work that follows another generation.
    fn with_generations<'b>(
        &'b mut self,
        generations: &'b concurrency::CounterGeneration,
    ) -> StateThread<'b> {
        StateThread {
            pcm: self.pcm,
            generations,
            replaced: self.replaced,
            serving: 0,
            processed_item: self.processed_item,
            consumer: self.consumer,
            closed_item: self.closed_item,
        }
    }
}

/// What the worker uses to synthesize: the phonemizer and Daniela's sessions.
pub(super) struct Session<'a, 'monitor> {
    cancellation: &'monitor cancellation::Monitor<'a>,
    pub(super) engine: Option<&'a mut ffi_espeak::EngineEspeak>,
    pub(super) serializer: &'a EncoderPiper<'a>,
    pub(super) message_decoder: &'a DecoderPiper<'a>,
    pub(super) configuration: &'a ConfigurationPiper,
    pub(super) area_phonemes: &'a mut [u8],
    pub(super) ids: &'a mut [i64],
    pub(super) space_decoding: &'a mut [f32],
    /// Size of the segments, with the time that the device took for the last ones.
    pace: PacePiper,
    speed: FactorSpeedPiper,
    setting: Option<&'a mut Setting>,
}

impl Session<'_, '_> {
    /// Phonemizes the order and speaks its pieces, so the first one does not wait for the rest.
    fn say(
        &mut self,
        order: &Order,
        current_status: &mut StateThread<'_>,
        ipa: &mut String,
        (clean, prepared_item): (&mut String, &mut String),
        capture: Option<&mut cache::Capture>,
    ) -> Result<(), ErrorPiperEngine> {
        let mut destination = Destination::new(current_status, order).with_capture(capture);
        if self.engine.is_none() {
            ipa.clear();
            ipa.push_str(text_of(order)?);
            return self.speak_pieces(ipa, order, &mut destination);
        }
        let spoken_text = text_c(order)?;
        let mut first = 0;
        loop {
            let round = Round::new(ipa, first);
            let is_wanted = || destination.current_state();
            let outcome = self.phonemize(spoken_text, round, (clean, prepared_item), is_wanted);
            // nobody waits for the rest of an order that was cut
            if !destination.current_state() {
                return Ok(());
            }
            let next = outcome?;
            self.speak_pieces(ipa, order, &mut destination)?;
            match next {
                Some(next) => first = next,
                None => return Ok(()),
            }
        }
    }

    /// Speaks the phonemes of a round piece by piece.
    fn speak_pieces(
        &mut self,
        ipa: &str,
        order: &Order,
        destination: &mut Destination<'_, '_>,
    ) -> Result<(), ErrorPiperEngine> {
        let configuration = self.configuration;
        let symbol = |text: &str| configuration.length_of_symbol(text);
        for piece in pieces(ipa, symbol).filter(|piece| !piece.trim().is_empty()) {
            self.speak(piece, order, destination)?;
        }
        Ok(())
    }

    /// The IPA of a round with eSpeak's phonemizer, clause by clause. Gives the first clause of the next
    /// one, if not all of them fitted.
    fn phonemize(
        &mut self,
        spoken_text: &CStr,
        mut round: Round<'_>,
        (clean, prepared_item): (&mut String, &mut String),
        is_wanted: impl FnMut() -> bool,
    ) -> Result<Option<usize>, ErrorPiperEngine> {
        let engine = self
            .engine
            .as_mut()
            .ok_or(ErrorPiperEngine::ModeIncompatible)?;
        let outcome =
            engine.phonemize_clauses(spoken_text, self.area_phonemes, is_wanted, |clause| {
                round.take(|| {
                    adapt_in(clause.ipa, clause.terminator, clean, prepared_item)
                        .map_err(|_| ErrorPiperEngine::Clause)?;
                    Ok(prepared_item.as_str())
                })
            });
        match outcome.map_err(ErrorPiperEngine::Espeak)? {
            ControlFlow::Break(next) => next.map(Some),
            ControlFlow::Continue(()) => Ok(None),
        }
    }

    /// Encodes a piece and decodes it by segments. A cut stops either model at once.
    fn speak(
        &mut self,
        piece: &str,
        order: &Order,
        destination: &mut Destination<'_, '_>,
    ) -> Result<(), ErrorPiperEngine> {
        let (mut encoding, cancellation) = self
            .serializer
            .prepare_order()
            .map_err(|_| ErrorPiperEngine::Model)?;
        let registration = self.cancellation.register_entry(order, cancellation);
        let mut area_encoding = AreaEncodingPiper::new(self.ids);
        let latent = encoding
            .serialize(piece, self.speed, &mut area_encoding)
            .map_err(|error| match error {
                // The text is at fault, so another device would fail in the same way.
                ErrorEncoderPiper::Phonemes(_) => ErrorPiperEngine::Clause,
                _ => ErrorPiperEngine::Model,
            })?;
        drop(registration);
        let frequency = self.configuration.frequency_hz();
        let (mut audio_stream, cancellation) = StreamSegmentsPiper::new(
            self.message_decoder,
            &latent,
            self.pace,
            destination.audio_ahead(frequency),
            destination.validity(),
        )
        .map_err(|_| ErrorPiperEngine::Model)?;
        let registration = self.cancellation.register_entry(order, cancellation);
        let outcome = pcm_settings::emit_segments(
            &mut audio_stream,
            self.space_decoding,
            destination,
            frequency,
            self.setting.as_deref_mut(),
        );
        self.pace = audio_stream.pace();
        drop(registration);
        outcome
    }
}

/// Lends the order's text.
fn text_of(order: &Order) -> Result<&str, ErrorPiperEngine> {
    let bytes = order
        .spoken_text
        .get(..order.length)
        .ok_or(ErrorPiperEngine::TextContent)?;
    std::str::from_utf8(bytes).map_err(|_| ErrorPiperEngine::TextContent)
}

/// Checks the order's text and lends its bytes with the terminator included.
fn text_c(order: &Order) -> Result<&CStr, ErrorPiperEngine> {
    text_of(order)?;
    let with_terminator = order
        .spoken_text
        .get(..=order.length)
        .ok_or(ErrorPiperEngine::TextContent)?;
    CStr::from_bytes_with_nul(with_terminator).map_err(|_| ErrorPiperEngine::TextContent)
}
