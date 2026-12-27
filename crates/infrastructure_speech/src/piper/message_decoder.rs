//! Partial cutting and decoding of Daniela High's split model.

mod audio_stream;
mod opening;
mod pace;
mod pane;
mod windows;

pub use audio_stream::{
    AcceptancePcmPiper, ErrorStreamPiper, StateStreamPiper, StreamSegmentsPiper, ValidityPiper,
};
use pace::RatePiper;
pub use pace::{CostPiper, ErrorRatePiper, PacePiper};
pub use windows::WindowsPiper;

use std::num::NonZeroUsize;
use std::time::Instant;

use ffi_onnxruntime::{
    CancellationOnnx, DataTensorOnnx, EnvironmentOnnx, ErrorOnnx, ExecutionOnnx, OutputTensorOnnx,
    SessionOnnx, TensorInputOnnx, ThreadsSession,
};

use super::{ErrorEncoderPiper, LatentPiper};
use pane::WindowPiper;

const CHANNELS: usize = 192;
pub(crate) const SAMPLES_PER_FRAME: usize = 256;

/// Portion of audio requested in latent frames. The last stretch may be shorter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SegmentPiper {
    pub startup_state: usize,
    pub pictures: NonZeroUsize,
}

/// Failure to prepare the decoder or to emit a Daniela stretch.
#[derive(Debug, thiserror::Error)]
pub enum ErrorDecoderPiper {
    #[error(transparent)]
    Onnx(#[from] ErrorOnnx),
    #[error(transparent)]
    Latent(#[from] ErrorEncoderPiper),
    #[error("piper.contrato_decodificador")]
    ContractDecoder,
    #[error("piper.tramo_fuera_del_latente")]
    StartOutsideOfLatent,
    #[error("piper.dimension_fuera_de_rango")]
    DimensionOutsideOfRange,
    #[error("piper.latente_incompatible")]
    LatentIncompatible,
    #[error("piper.area_decodificacion_insuficiente")]
    AreaInsufficient { necessary_items: usize },
    #[error("piper.forma_pcm")]
    FormPcm,
    #[error("piper.pcm_no_finito")]
    PcmNoFinite,
}

/// Daniela High decoder with a context margin configurable per edge.
pub struct DecoderPiper<'model> {
    sessions: SessionsDecoder<'model>,
    margin: usize,
}

enum SessionsDecoder<'model> {
    /// One session accepts any width.
    Variable(SessionOnnx<'model>),
    /// One session for each width, from the narrowest.
    Fixed(WindowsPiper, [SessionOnnx<'model>; 2]),
}

struct OrderDecodingPiper<'session> {
    message_decoder: &'session DecoderPiper<'session>,
    execution: ExecutionOnnx<'session>,
}

struct PcmSegmentPiper<'project_data> {
    pane: WindowPiper,
    output_result: OutputTensorOnnx<'project_data, 1>,
}

impl<'model> DecoderPiper<'model> {
    /// Prepares Daniela's split graph, with one input and one output.
    ///
    /// # Errors
    ///
    /// Propagates load errors or an incompatible count of inputs and outputs.
    pub fn prepare_daniela(
        environment: &'model EnvironmentOnnx<'_>,
        model: &'model [u8],
        threads: ThreadsSession,
        margin: usize,
    ) -> Result<Self, ErrorDecoderPiper> {
        Self::from_session_daniela(environment.create_session(model, threads)?, margin)
    }

    /// Validates and adopts a session already prepared for Daniela's decoder graph.
    ///
    /// # Errors
    ///
    /// Rejects session errors or a graph that does not have one input and one output.
    pub fn from_session_daniela(
        session: SessionOnnx<'model>,
        margin: usize,
    ) -> Result<Self, ErrorDecoderPiper> {
        check_contract(&session)?;
        Ok(Self {
            sessions: SessionsDecoder::Variable(session),
            margin,
        })
    }

    /// Adopts one session for each of the two widths, in the same order.
    ///
    /// # Errors
    ///
    /// Rejects a session without exactly one input and one output.
    pub fn from_fixed_sessions(
        sessions: [SessionOnnx<'model>; 2],
        windows: WindowsPiper,
    ) -> Result<Self, ErrorDecoderPiper> {
        sessions.iter().try_for_each(check_contract)?;
        Ok(Self {
            sessions: SessionsDecoder::Fixed(windows, sessions),
            margin: windows.margin(),
        })
    }

    /// The fixed windows of the device, if it has them.
    pub(super) const fn windows(&self) -> Option<WindowsPiper> {
        match self.sessions {
            SessionsDecoder::Variable(_) => None,
            SessionsDecoder::Fixed(windows, _) => Some(windows),
        }
    }

    /// Number of f32 elements needed to gather a maximum chunk with both margins.
    ///
    /// Fixed windows decide the size by themselves.
    ///
    /// # Errors
    ///
    /// Rejects a size that cannot be represented as an element count.
    pub fn capacity_area(&self, greatest: NonZeroUsize) -> Result<usize, ErrorDecoderPiper> {
        match self
            .windows()
            .and_then(|windows| windows.widths().last().copied())
        {
            Some(width) => Ok(width * CHANNELS),
            None => WindowPiper::capacity_area(greatest, self.margin),
        }
    }

    /// Creates an order and its cancellation handle before emitting its chunks.
    ///
    /// # Errors
    ///
    /// Propagates the error from creating ONNX Runtime options.
    fn prepare_order(
        &self,
    ) -> Result<(OrderDecodingPiper<'_>, CancellationOnnx<'model>), ErrorDecoderPiper> {
        let (SessionsDecoder::Variable(session) | SessionsDecoder::Fixed(_, [session, _])) =
            &self.sessions;
        let (execution, cancel) = session.prepare_execution()?;
        let order = OrderDecodingPiper {
            message_decoder: self,
            execution,
        };
        Ok((order, cancel))
    }

    /// Decodes the chunk with context and lends its central PCM during the call to the receiver.
    ///
    /// The space receives only the trimmed tensor, in channel order. It can be reused across
    /// chunks. The caller controls progress and may interrupt between calls.
    ///
    /// # Errors
    ///
    /// Rejects a start outside the latent, a short area, incompatible dimensions or ONNX failures.
    /// In those cases the receiver is not invoked.
    pub fn decode_segment<R>(
        &self,
        latent: &LatentPiper<'_>,
        range_segment: SegmentPiper,
        space: &mut [f32],
        receive: impl FnOnce(&[f32]) -> R,
    ) -> Result<R, ErrorDecoderPiper> {
        let (session, pane) = self.place(range_segment, latent.form().pictures)?;
        infer(session, pane, latent, space, execute_alone)?.lend(receive)
    }

    /// Decodes the beginning of a phrase in each session, so none of them starts cold.
    ///
    /// It also tells how long the device takes.
    ///
    /// # Errors
    ///
    /// Propagates the failures of the sessions and of the check of the samples.
    pub fn rehearse<E: From<ErrorDecoderPiper>>(
        &self,
        latent: &LatentPiper<'_>,
        space: &mut [f32],
        check: impl Fn(&[f32]) -> Result<(), E>,
    ) -> Result<CostPiper, E> {
        let mut cost = CostPiper::default();
        for (session, pane) in self.first_windows(latent.form().pictures)? {
            let (start, width) = (Instant::now(), pane.width());
            infer(session, pane, latent, space, execute_alone)?.lend(&check)??;
            cost = CostPiper::new_item(start.elapsed(), width);
        }
        Ok(cost)
    }

    // The beginning of a phrase in the window of each session.
    fn first_windows(
        &self,
        total: usize,
    ) -> Result<Vec<(&SessionOnnx<'model>, WindowPiper)>, ErrorDecoderPiper> {
        let start = |pictures| {
            let range_segment = SegmentPiper {
                startup_state: 0,
                pictures: NonZeroUsize::new(pictures).ok_or(ErrorDecoderPiper::FormPcm)?,
            };
            WindowPiper::calculate(range_segment, total, self.margin)
        };
        match &self.sessions {
            SessionsDecoder::Variable(session) => Ok(vec![(session, start(total)?)]),
            SessionsDecoder::Fixed(windows, sessions) => windows
                .widths()
                .into_iter()
                .zip(sessions)
                .map(|(width, session)| {
                    let pane = start(total.min(width - self.margin))?;
                    Ok((session, pane.widen(width, total)?))
                })
                .collect(),
        }
    }

    // The window of a segment and the narrowest session that accepts it.
    fn place(
        &self,
        range_segment: SegmentPiper,
        total: usize,
    ) -> Result<(&SessionOnnx<'model>, WindowPiper), ErrorDecoderPiper> {
        let pane = WindowPiper::calculate(range_segment, total, self.margin)?;
        match &self.sessions {
            SessionsDecoder::Variable(session) => Ok((session, pane)),
            SessionsDecoder::Fixed(windows, sessions) => {
                let (width, session) = windows
                    .widths()
                    .into_iter()
                    .zip(sessions)
                    .find(|&(width, _)| width >= pane.width())
                    .ok_or(ErrorDecoderPiper::DimensionOutsideOfRange)?;
                Ok((session, pane.widen(width, total)?))
            }
        }
    }
}

// Reject a graph that is not the decoder.
fn check_contract(session: &SessionOnnx<'_>) -> Result<(), ErrorDecoderPiper> {
    if session.amount_entries()? != 1 || session.amount_outputs()? != 1 {
        return Err(ErrorDecoderPiper::ContractDecoder);
    }
    Ok(())
}

// Run a session outside any order.
fn execute_alone<'project_data>(
    session: &'project_data SessionOnnx<'_>,
    input_entry: TensorInputOnnx<'project_data>,
) -> Result<OutputTensorOnnx<'project_data, 1>, ErrorOnnx> {
    session.execute([(c"z", input_entry)], c"output")
}

// Copy the window of the latent and decode it.
fn infer<'project_data, 'model>(
    session: &'project_data SessionOnnx<'model>,
    pane: WindowPiper,
    latent: &LatentPiper<'_>,
    space: &'project_data mut [f32],
    execute: impl FnOnce(
        &'project_data SessionOnnx<'model>,
        TensorInputOnnx<'project_data>,
    ) -> Result<OutputTensorOnnx<'project_data, 1>, ErrorOnnx>,
) -> Result<PcmSegmentPiper<'project_data>, ErrorDecoderPiper> {
    let project_data = pane.copy_latent(latent.view()?.project_data, latent.form(), space)?;
    let width = integer(pane.width())?;
    let channels = integer(CHANNELS)?;
    let input_entry = session.tensor(&[1, channels, width], DataTensorOnnx::Real(project_data))?;
    let output_result = execute(session, input_entry)?;
    Ok(PcmSegmentPiper {
        pane,
        output_result,
    })
}

impl OrderDecodingPiper<'_> {
    fn decode_segment<R>(
        &mut self,
        latent: &LatentPiper<'_>,
        range_segment: SegmentPiper,
        space: &mut [f32],
        receive: impl FnOnce(&[f32]) -> R,
    ) -> Result<R, ErrorDecoderPiper> {
        let (session, pane) = self
            .message_decoder
            .place(range_segment, latent.form().pictures)?;
        infer(session, pane, latent, space, |session, input_entry| {
            self.execution
                .execute_in(session, [(c"z", input_entry)], c"output")
        })?
        .lend(receive)
    }
}

impl PcmSegmentPiper<'_> {
    fn lend<R>(self, receive: impl FnOnce(&[f32]) -> R) -> Result<R, ErrorDecoderPiper> {
        let view = self.output_result.view_f32()?;
        if view.form != [1, 1, 1, self.pane.samples()] {
            return Err(ErrorDecoderPiper::FormPcm);
        }
        let pcm = &view.project_data[self.pane.center_pcm()];
        // a device may fail after its warmup, and the phrase is said again on the processor
        if !pcm.iter().all(|sample| sample.is_finite()) {
            return Err(ErrorDecoderPiper::PcmNoFinite);
        }
        Ok(receive(pcm))
    }
}

fn integer(number: usize) -> Result<i64, ErrorDecoderPiper> {
    i64::try_from(number).map_err(|_| ErrorDecoderPiper::DimensionOutsideOfRange)
}
