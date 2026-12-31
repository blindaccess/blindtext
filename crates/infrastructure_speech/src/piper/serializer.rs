//! Runs the encoder of a single-speaker Piper eSpeak voice.

use std::ffi::CStr;

use ffi_onnxruntime::{
    CancellationOnnx, DataTensorOnnx, EnvironmentOnnx, ErrorOnnx, ExecutionOnnx, OutputTensorOnnx,
    SessionOnnx, TensorInputOnnx, ThreadsSession, ViewTensorF32,
};

use super::{ConfigurationPiper, ErrorEncodingPiper, InferencePiper};

const ENTRIES: usize = 3;
type EntriesEncoder<'project_data> = [(&'static CStr, TensorInputOnnx<'project_data>); ENTRIES];

/// Failure to load, feed or run the Piper encoder.
#[derive(Debug, thiserror::Error)]
pub enum ErrorEncoderPiper {
    #[error(transparent)]
    Phonemes(#[from] ErrorEncodingPiper),
    #[error(transparent)]
    Onnx(#[from] ErrorOnnx),
    #[error("piper.contrato_codificador")]
    ContractEncoder,
    #[error("piper.forma_latente")]
    FormLatent,
    #[error("piper.velocidad_invalida")]
    SpeedInvalidates,
    #[error("piper.escala_duracion_invalida")]
    ScaleDurationInvalidates,
}

/// Speed factor relative to the configured voice. Above one shortens the duration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FactorSpeedPiper(f32);

impl FactorSpeedPiper {
    /// Uses the duration the model declares.
    pub const NORMAL: Self = Self(1.0);

    /// Validates a Piper speed factor.
    ///
    /// # Errors
    ///
    /// Rejects factors that are not positive or not finite.
    pub fn new(factor: f32) -> Result<Self, ErrorEncoderPiper> {
        if !positive_finite(factor) {
            return Err(ErrorEncoderPiper::SpeedInvalidates);
        }
        Ok(Self(factor))
    }

    fn adjust_duration(self, scale_base: f32) -> Result<f32, ErrorEncoderPiper> {
        let scale_extent = scale_base / self.0;
        if !positive_finite(scale_extent) {
            return Err(ErrorEncoderPiper::ScaleDurationInvalidates);
        }
        Ok(scale_extent)
    }
}

fn positive_finite(input_value: f32) -> bool {
    input_value > 0.0 && input_value.is_finite()
}

/// Reusable caller memory for the three input tensors.
pub struct AreaEncodingPiper<'ids> {
    ids: &'ids mut [i64],
    sequence_length: [i64; 1],
    scales: [f32; 3],
}

impl<'ids> AreaEncodingPiper<'ids> {
    /// Uses the caller's identifier buffer and keeps the other two tensors next to it.
    #[must_use]
    pub fn new(ids: &'ids mut [i64]) -> Self {
        Self {
            ids,
            sequence_length: [0],
            scales: [0.0; 3],
        }
    }
}

/// Prepared encoder session and the metadata that define its inputs.
pub struct EncoderPiper<'model> {
    session: SessionOnnx<'model>,
    configuration: &'model ConfigurationPiper,
}

/// Cancellable options for an order of the Daniela encoder.
pub struct OrderEncodingPiper<'session> {
    serializer: &'session EncoderPiper<'session>,
    execution: ExecutionOnnx<'session>,
}

/// Dimensions of a single-element batch latent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormLatentPiper {
    pub channels: usize,
    pub pictures: usize,
}

/// Result with the tensor and the loan of the inputs that ONNX Runtime uses.
pub struct LatentPiper<'order> {
    tensor: OutputTensorOnnx<'order, ENTRIES>,
    form: FormLatentPiper,
}

impl<'model> EncoderPiper<'model> {
    /// Prepares the split model of a single-speaker Piper voice.
    ///
    /// # Errors
    ///
    /// Rejects a session that fails to load or does not declare three inputs and at least one
    /// output.
    pub fn prepare(
        environment: &'model EnvironmentOnnx<'_>,
        model: &'model [u8],
        configuration: &'model ConfigurationPiper,
        threads: ThreadsSession,
    ) -> Result<Self, ErrorEncoderPiper> {
        Self::from_session(environment.create_session(model, threads)?, configuration)
    }

    /// Validates and adopts a session already prepared for the encoder graph.
    ///
    /// # Errors
    ///
    /// Rejects session errors or an incompatible count of inputs and outputs.
    pub fn from_session(
        session: SessionOnnx<'model>,
        configuration: &'model ConfigurationPiper,
    ) -> Result<Self, ErrorEncoderPiper> {
        if session.amount_entries()? != ENTRIES || session.amount_outputs()? == 0 {
            return Err(ErrorEncoderPiper::ContractEncoder);
        }
        Ok(Self {
            session,
            configuration,
        })
    }

    /// Prepares the order's options and the handle that can request its cut.
    ///
    /// # Errors
    ///
    /// Propagates the failure when preparing ONNX Runtime options.
    pub fn prepare_order(
        &self,
    ) -> Result<(OrderEncodingPiper<'_>, CancellationOnnx<'_>), ErrorEncoderPiper> {
        let (execution, cancel) = self.session.prepare_execution()?;
        let order = OrderEncodingPiper {
            serializer: self,
            execution,
        };
        Ok((order, cancel))
    }

    /// A sound that the voice of this encoder knows.
    pub(super) fn trial_sound(&self) -> Option<&str> {
        self.configuration.trial_sound()
    }

    /// Encodes eSpeak phonemes and lends the caller's area until the latent is released.
    ///
    /// # Errors
    ///
    /// Propagates encoding and inference errors. Requires an f32 latent on CPU of shape `[1,
    /// channels, frames]` with positive dimensions.
    pub fn serialize<'order>(
        &'order self,
        phonemes: &str,
        area: &'order mut AreaEncodingPiper<'_>,
    ) -> Result<LatentPiper<'order>, ErrorEncoderPiper> {
        self.encode_with_inference(
            phonemes,
            self.configuration.inference(),
            area,
            |input_entry| self.session.execute(input_entry, c"z"),
        )
    }

    /// Adjusts this order's speed by dividing the model's duration scale by the factor.
    ///
    /// # Errors
    ///
    /// Rejects a resulting scale that is not positive or not finite before writing to the area.
    /// Propagates the encoding and inference errors of [`Self::serialize`].
    pub fn encode_with_speed<'order>(
        &'order self,
        phonemes: &str,
        speed: FactorSpeedPiper,
        area: &'order mut AreaEncodingPiper<'_>,
    ) -> Result<LatentPiper<'order>, ErrorEncoderPiper> {
        let inference = self.inference_to_speed(speed)?;
        self.encode_with_inference(phonemes, inference, area, |input_entry| {
            self.session.execute(input_entry, c"z")
        })
    }

    fn inference_to_speed(
        &self,
        speed: FactorSpeedPiper,
    ) -> Result<InferencePiper, ErrorEncoderPiper> {
        let mut inference = self.configuration.inference();
        inference.scale_duration = speed.adjust_duration(inference.scale_duration)?;
        Ok(inference)
    }

    fn encode_with_inference<'order>(
        &'order self,
        phonemes: &str,
        inference: InferencePiper,
        area: &'order mut AreaEncodingPiper<'_>,
        execute: impl FnOnce(
            EntriesEncoder<'order>,
        ) -> Result<OutputTensorOnnx<'order, ENTRIES>, ErrorOnnx>,
    ) -> Result<LatentPiper<'order>, ErrorEncoderPiper> {
        let quantity = self.configuration.write_ids(phonemes, area.ids)?;
        let sequence_length =
            i64::try_from(quantity).map_err(|_| ErrorEncodingPiper::LengthOutsideOfRange)?;
        area.sequence_length = [sequence_length];
        area.scales = [
            inference.noise_generator,
            inference.scale_duration,
            inference.noise_duration,
        ];

        let ids = self.session.tensor(
            &[1, sequence_length],
            DataTensorOnnx::Integers(&mut area.ids[..quantity]),
        )?;
        let sequence_length = self
            .session
            .tensor(&[1], DataTensorOnnx::Integers(&mut area.sequence_length))?;
        let scales = self
            .session
            .tensor(&[3], DataTensorOnnx::Real(&mut area.scales))?;
        let tensor = execute([
            (c"input", ids),
            (c"input_lengths", sequence_length),
            (c"scales", scales),
        ])?;
        let form = FormLatentPiper::from_onnx(tensor.view_f32()?.form)?;
        Ok(LatentPiper { tensor, form })
    }
}

impl<'session> OrderEncodingPiper<'session> {
    /// Runs the encoder with the order's options and its speed.
    ///
    /// # Errors
    ///
    /// Propagates a cut or any other encoding or inference failure.
    pub fn serialize<'project_data>(
        &mut self,
        phonemes: &str,
        speed: FactorSpeedPiper,
        area: &'project_data mut AreaEncodingPiper<'_>,
    ) -> Result<LatentPiper<'project_data>, ErrorEncoderPiper>
    where
        'session: 'project_data,
    {
        let inference = self.serializer.inference_to_speed(speed)?;
        self.serializer
            .encode_with_inference(phonemes, inference, area, |input_entry| {
                self.execution.execute(input_entry, c"z")
            })
    }
}

impl FormLatentPiper {
    fn from_onnx(axes: &[i64]) -> Result<Self, ErrorEncoderPiper> {
        let [1, channels, pictures] = *axes else {
            return Err(ErrorEncoderPiper::FormLatent);
        };
        if channels <= 0 || pictures <= 0 {
            return Err(ErrorEncoderPiper::FormLatent);
        }
        let transform = |coordinate_axis| {
            usize::try_from(coordinate_axis).map_err(|_| ErrorEncoderPiper::FormLatent)
        };
        Ok(Self {
            channels: transform(channels)?,
            pictures: transform(pictures)?,
        })
    }
}

impl LatentPiper<'_> {
    /// Validated channel and frame dimensions.
    #[must_use]
    pub const fn form(&self) -> FormLatentPiper {
        self.form
    }

    /// Lends the latent data in channel and frame order.
    ///
    /// # Errors
    ///
    /// Returns an error if ONNX Runtime fails to lend the tensor.
    pub fn view(&self) -> Result<ViewTensorF32<'_>, ErrorEncoderPiper> {
        Ok(self.tensor.view_f32()?)
    }

    /// Lends the full latent to a session of the same runtime.
    #[must_use]
    pub fn as_input(&self) -> TensorInputOnnx<'_> {
        self.tensor.as_input()
    }
}

#[cfg(test)]
mod test_suite {
    use super::{ErrorEncoderPiper, FactorSpeedPiper, FormLatentPiper};

    #[test]
    fn rejects_nonpositive_and_nonfinite_factors() {
        for factor in [0.0, -0.0, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(matches!(
                FactorSpeedPiper::new(factor),
                Err(ErrorEncoderPiper::SpeedInvalidates)
            ));
        }
    }

    #[test]
    fn voice_scale_is_divided_and_value_is_preserved_at_normal_speed() {
        let scale_base: f32 = 1.5;
        for (speed, expected_item) in [(0.5_f32, 3.0_f32), (2.0, 0.75)] {
            let factor = FactorSpeedPiper::new(speed).unwrap();
            let scale_extent = factor.adjust_duration(scale_base).unwrap();
            assert_eq!(scale_extent.to_bits(), expected_item.to_bits());
        }
        assert_eq!(
            FactorSpeedPiper::NORMAL
                .adjust_duration(scale_base)
                .unwrap()
                .to_bits(),
            scale_base.to_bits()
        );
    }

    #[test]
    fn rejects_quotients_that_overflow_or_round_to_zero() {
        for (speed, scale_extent) in [(f32::MIN_POSITIVE, 8.0), (f32::MAX, f32::MIN_POSITIVE)] {
            let factor = FactorSpeedPiper::new(speed).unwrap();
            assert!(matches!(
                factor.adjust_duration(scale_extent),
                Err(ErrorEncoderPiper::ScaleDurationInvalidates)
            ));
        }
    }

    #[test]
    fn accepts_batch_of_channels_and_positive_frames() {
        assert!(matches!(
            FormLatentPiper::from_onnx(&[1, 192, 43]),
            Ok(FormLatentPiper {
                channels: 192,
                pictures: 43,
            })
        ));
    }

    #[test]
    fn rejects_other_batches_ranges_and_nonpositive_axes() {
        for axes in [&[2, 192, 43][..], &[1, 43], &[1, 0, 43], &[1, 192, -1]] {
            assert!(matches!(
                FormLatentPiper::from_onnx(axes),
                Err(ErrorEncoderPiper::FormLatent)
            ));
        }
    }
}
