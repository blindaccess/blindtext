//! Run the graphs of each voice.

use std::error::Error;
use std::num::NonZeroU8;
use std::path::Path;

use ffi_onnxruntime::DataTensorOnnx::{Integers, Real};
use ffi_onnxruntime::{EnvironmentOnnx, SessionOnnx, ThreadsSession};

type Outcome<T> = Result<T, Box<dyn Error>>;

const KOKORO_TOKENS: usize = 96;
const LATENT_CHANNELS: usize = 144;
const SAMPLES_PER_LATENT: f32 = 3072.0;
const SILENCE: f32 = 0.001;

/// A voice that returns a whole phrase.
pub(super) trait Voice {
    fn frequency(&self) -> u32;
    fn speak(&self, phrase: &Path) -> Outcome<Vec<f32>>;
}

pub(super) struct Kokoro<'a>(SessionOnnx<'a>);

pub(super) struct Supertonic<'a> {
    duration: SessionOnnx<'a>,
    encoder: SessionOnnx<'a>,
    estimator: SessionOnnx<'a>,
    vocoder: SessionOnnx<'a>,
    style_duration: Vec<f32>,
    style_text: Vec<f32>,
    steps: NonZeroU8,
}

impl<'a> Kokoro<'a> {
    pub(super) fn new(environment: &'a EnvironmentOnnx<'_>, files: &'a [Vec<u8>]) -> Outcome<Self> {
        Ok(Self(session(environment, files, 0)?))
    }
}

impl Voice for Kokoro<'_> {
    fn frequency(&self) -> u32 {
        24_000
    }

    // The graph always computes its 4.5 seconds of audio.
    fn speak(&self, phrase: &Path) -> Outcome<Vec<f32>> {
        let mut ids = tokens(&phrase.with_extension("kokoro"))?;
        let mut length = [i64::try_from(ids.len())?];
        ids.resize(KOKORO_TOKENS, 0);
        let mut style = reals(&phrase.with_extension("style"))?;
        let mut speed = [1.0];
        let session = &self.0;
        let output = session.execute(
            [
                (c"input_ids", session.tensor(&[1, 96], Integers(&mut ids))?),
                (c"style", session.tensor(&[1, 256], Real(&mut style))?),
                (c"speed", session.tensor(&[1], Real(&mut speed))?),
                (
                    c"input_lengths",
                    session.tensor(&[1], Integers(&mut length))?,
                ),
            ],
            c"waveform",
        )?;
        without_tail(output.view_f32()?.project_data)
    }
}

impl<'a> Supertonic<'a> {
    pub(super) fn new(
        environment: &'a EnvironmentOnnx<'_>,
        files: &'a [Vec<u8>],
        inputs: &Path,
        steps: NonZeroU8,
    ) -> Outcome<Self> {
        Ok(Self {
            duration: session(environment, files, 0)?,
            encoder: session(environment, files, 1)?,
            estimator: session(environment, files, 2)?,
            vocoder: session(environment, files, 3)?,
            style_duration: reals(&inputs.join("supertonic.dp"))?,
            style_text: reals(&inputs.join("supertonic.ttl"))?,
            steps,
        })
    }

    // Predict the length of the phrase in seconds.
    fn seconds(&self, ids: &mut [i64], mask: &mut [f32]) -> Outcome<f32> {
        let count = i64::try_from(ids.len())?;
        let mut style = self.style_duration.clone();
        let session = &self.duration;
        let output = session.execute(
            [
                (c"text_ids", session.tensor(&[1, count], Integers(ids))?),
                (c"style_dp", session.tensor(&[1, 8, 16], Real(&mut style))?),
                (c"text_mask", session.tensor(&[1, 1, count], Real(mask))?),
            ],
            c"duration",
        )?;
        let seconds = output.view_f32()?.project_data.first().copied();
        seconds.ok_or_else(|| "empty duration".into())
    }

    // Encode the text once for every step.
    fn encode(&self, ids: &mut [i64], mask: &mut [f32]) -> Outcome<(Vec<i64>, Vec<f32>)> {
        let count = i64::try_from(ids.len())?;
        let mut style = self.style_text.clone();
        let session = &self.encoder;
        let output = session.execute(
            [
                (c"text_ids", session.tensor(&[1, count], Integers(ids))?),
                (
                    c"style_ttl",
                    session.tensor(&[1, 50, 256], Real(&mut style))?,
                ),
                (c"text_mask", session.tensor(&[1, 1, count], Real(mask))?),
            ],
            c"text_emb",
        )?;
        let view = output.view_f32()?;
        Ok((view.form.to_vec(), view.project_data.to_vec()))
    }

    // Remove the noise in the requested number of steps.
    fn refine(
        &self,
        latent: &mut Vec<f32>,
        text: &mut (Vec<i64>, Vec<f32>),
        mask: &mut [f32],
    ) -> Outcome<()> {
        let frames = i64::try_from(latent.len() / LATENT_CHANNELS)?;
        let lengths = [frames, i64::try_from(mask.len())?];
        let mut style = self.style_text.clone();
        for step in 0..self.steps.get() {
            *latent = self.refine_once(step, lengths, latent, text, (mask, &mut style))?;
        }
        Ok(())
    }

    // Run one step over the whole latent.
    fn refine_once(
        &self,
        step: u8,
        [frames, count]: [i64; 2],
        latent: &mut [f32],
        text: &mut (Vec<i64>, Vec<f32>),
        (mask, style): (&mut [f32], &mut [f32]),
    ) -> Outcome<Vec<f32>> {
        let mut whole = vec![1.0; latent.len() / LATENT_CHANNELS];
        let (mut current, mut total) = ([f32::from(step)], [f32::from(self.steps.get())]);
        let real = |shape: &[i64], data| self.estimator.tensor(shape, Real(data));
        let inputs = [
            (c"noisy_latent", real(&[1, 144, frames], latent)?),
            (c"text_emb", real(&text.0, &mut text.1)?),
            (c"style_ttl", real(&[1, 50, 256], style)?),
            (c"latent_mask", real(&[1, 1, frames], &mut whole)?),
            (c"text_mask", real(&[1, 1, count], mask)?),
            (c"current_step", real(&[1], &mut current)?),
            (c"total_step", real(&[1], &mut total)?),
        ];
        let output = self.estimator.execute(inputs, c"denoised_latent")?;
        Ok(output.view_f32()?.project_data.to_vec())
    }
}

impl Voice for Supertonic<'_> {
    fn frequency(&self) -> u32 {
        44_100
    }

    // The vocoder needs the finished latent, so the first sound waits for every step.
    fn speak(&self, phrase: &Path) -> Outcome<Vec<f32>> {
        let mut ids = integers(&phrase.with_extension("supertonic"))?;
        let mut mask = vec![1.0; ids.len()];
        let seconds = self.seconds(&mut ids, &mut mask)?;
        let mut text = self.encode(&mut ids, &mut mask)?;
        let frames = (seconds * 44_100.0 / SAMPLES_PER_LATENT).ceil();
        let mut latent = noise(LATENT_CHANNELS * format!("{frames}").parse::<usize>()?);
        self.refine(&mut latent, &mut text, &mut mask)?;
        let frames = i64::try_from(latent.len() / LATENT_CHANNELS)?;
        let latent = self.vocoder.tensor(&[1, 144, frames], Real(&mut latent))?;
        let output = self.vocoder.execute([(c"latent", latent)], c"wav_tts")?;
        Ok(output.view_f32()?.project_data.to_vec())
    }
}

// Cut the silent tail, after refusing a sample that is not a number anywhere.
fn without_tail(samples: &[f32]) -> Outcome<Vec<f32>> {
    if !samples.iter().all(|sample| sample.is_finite()) {
        return Err("the voice gave an invalid sample".into());
    }
    let end = samples.iter().rposition(|sample| sample.abs() > SILENCE);
    Ok(samples[..end.map_or(0, |end| end + 1)].to_vec())
}

// Open one graph on the shared threads.
fn session<'a>(
    environment: &'a EnvironmentOnnx<'_>,
    files: &'a [Vec<u8>],
    index: usize,
) -> Outcome<SessionOnnx<'a>> {
    let file = files.get(index).ok_or("missing model")?;
    Ok(environment.create_session(file, ThreadsSession::SharedItems)?)
}

// Repeat the same normal noise in every run.
fn noise(count: usize) -> Vec<f32> {
    let mut state = 0x9e37_79b9_u32;
    let mut uniform = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        f32::from(u16::try_from(state >> 16).unwrap_or(1).max(1)) / 65_536.0
    };
    (0..count)
        .map(|_| (-2.0 * uniform().ln()).sqrt() * (std::f32::consts::TAU * uniform()).cos())
        .collect()
}

// Refuse a file that ends in the middle of a number.
fn whole(rest: &[u8]) -> Outcome<()> {
    if rest.is_empty() {
        Ok(())
    } else {
        Err("the file ends in the middle of a number".into())
    }
}

// Read the tokens of a phrase, if the graph has a place for all of them.
fn tokens(path: &Path) -> Outcome<Vec<i64>> {
    let ids = integers(path)?;
    if ids.len() > KOKORO_TOKENS {
        return Err(format!("{} tokens do not fit in {KOKORO_TOKENS}", ids.len()).into());
    }
    Ok(ids)
}

fn integers(path: &Path) -> Outcome<Vec<i64>> {
    let bytes = super::regular_file::read(path)?;
    let (values, rest) = bytes.as_chunks::<8>();
    whole(rest)?;
    Ok(values.iter().copied().map(i64::from_le_bytes).collect())
}

fn reals(path: &Path) -> Outcome<Vec<f32>> {
    let bytes = super::regular_file::read(path)?;
    let (values, rest) = bytes.as_chunks::<4>();
    whole(rest)?;
    Ok(values.iter().copied().map(f32::from_le_bytes).collect())
}

#[cfg(test)]
mod test_suite {
    // A broken sample after the voice is not cut away with the silence.
    #[test]
    fn an_invalid_tail_is_refused() {
        assert!(super::without_tail(&[0.1, f32::NAN]).is_err());
        assert_eq!(super::without_tail(&[0.1, 0.0]).ok(), Some(vec![0.1]));
    }
}
