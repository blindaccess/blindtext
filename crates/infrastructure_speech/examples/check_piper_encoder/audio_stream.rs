use std::num::NonZeroUsize;
use std::time::Duration;

use concurrency::CounterGeneration;
use domain::DanielaDuration;
use ffi_onnxruntime::ErrorOnnx;
use infrastructure_speech::piper::{
    AcceptancePcmPiper, ConfigurationPiper, CostPiper, DecoderPiper, ErrorDecoderPiper,
    ErrorStreamPiper, LatentPiper, PacePiper, StateStreamPiper, StreamSegmentsPiper, ValidityPiper,
};

const JUMP: usize = 256;

// Short segments of a device that keeps up with the voice.
fn short_segments(configuration: &ConfigurationPiper) -> PacePiper {
    let cost = CostPiper::new_item(Duration::from_millis(3), 1);
    let ceiling = NonZeroUsize::MIN.saturating_add(15);
    let duration = DanielaDuration::default();
    PacePiper::new_item(configuration.frequency_hz(), duration, ceiling, cost)
}

pub(super) fn inspect_state(
    message_decoder: &DecoderPiper<'_>,
    latent: &LatentPiper<'_>,
    configuration: &ConfigurationPiper,
    area: &mut [f32],
) -> Result<(), Box<dyn std::error::Error>> {
    let pace = short_segments(configuration);
    let generations = CounterGeneration::new_item();
    let validity = ValidityPiper::of_order(&generations, generations.current_item());
    let (mut audio_stream, mut cancel) =
        StreamSegmentsPiper::new_item(message_decoder, latent, pace, Duration::ZERO, validity)?;
    accept_first_segment(&mut audio_stream, area, &generations)?;
    assert!(generations.move_ahead().is_some());
    check_stale(&mut audio_stream)?;

    let validity = ValidityPiper::of_order(&generations, generations.current_item());
    let (mut new_instance, _command_new) =
        StreamSegmentsPiper::new_item(message_decoder, latent, pace, Duration::ZERO, validity)?;
    cancel.cancel()?;
    accept_first_segment(&mut new_instance, area, &generations)?;
    let (mut cut_operation, mut cutoff) =
        StreamSegmentsPiper::new_item(message_decoder, latent, pace, Duration::ZERO, validity)?;
    cutoff.cancel()?;
    check_cutoff(&mut cut_operation, area);
    println!("Piper Daniela: reintento, descarte por generación y corte de Run comprobados");
    Ok(())
}

fn accept_first_segment(
    audio_stream: &mut StreamSegmentsPiper<'_>,
    area: &mut [f32],
    generations: &CounterGeneration,
) -> Result<(), ErrorStreamPiper> {
    let declined = audio_stream.emit_next(area, |_, _| AcceptancePcmPiper::Denied)?;
    assert_eq!(declined, StateStreamPiper::Denied);
    let mut samples = 0;
    let accepted = audio_stream.emit_next(area, |pcm, mark| {
        samples = pcm.len();
        assert_eq!(mark, generations.current_item());
        AcceptancePcmPiper::Queued {
            audio_pending: Duration::from_millis(30),
        }
    })?;
    let StateStreamPiper::Emitted(range_segment) = accepted else {
        panic!("el primer tramo debía emitir audio: {accepted:?}");
    };
    assert_eq!(range_segment.startup_state, 0);
    assert!(samples > 0 && samples <= range_segment.pictures.get() * JUMP);
    Ok(())
}

fn check_stale(audio_stream: &mut StreamSegmentsPiper<'_>) -> Result<(), ErrorStreamPiper> {
    // The empty area checks that the rejection happens before the tensor is prepared.
    let current_status =
        audio_stream.emit_next(&mut [], |_, _| panic!("una orden obsoleta no publica PCM"))?;
    assert_eq!(current_status, StateStreamPiper::Obsolete);
    Ok(())
}

fn check_cutoff(audio_stream: &mut StreamSegmentsPiper<'_>, area: &mut [f32]) {
    let current_status = audio_stream.emit_next(area, |_, _| {
        panic!("una orden con Run cancelado no publica PCM")
    });
    assert!(matches!(
        current_status,
        Err(ErrorStreamPiper::Decoder(ErrorDecoderPiper::Onnx(
            ErrorOnnx::Operation {
                operation: "Run",
                ..
            },
        )))
    ));
}

pub(super) fn check_continuity(
    message_decoder: &DecoderPiper<'_>,
    latent: &LatentPiper<'_>,
    configuration: &ConfigurationPiper,
    area: &mut [f32],
    complete_item: &[f32],
) -> Result<(), Box<dyn std::error::Error>> {
    let pace = short_segments(configuration);
    let generations = CounterGeneration::new_item();
    let validity = ValidityPiper::of_order(&generations, generations.current_item());
    let (mut audio_stream, _cancel) =
        StreamSegmentsPiper::new_item(message_decoder, latent, pace, Duration::ZERO, validity)?;
    let mut heard = Vec::with_capacity(complete_item.len());
    loop {
        let current_status = audio_stream.emit_next(area, |pcm, _| {
            heard.extend_from_slice(pcm);
            AcceptancePcmPiper::Queued {
                audio_pending: Duration::from_millis(180),
            }
        })?;
        match current_status {
            StateStreamPiper::Completed => break,
            StateStreamPiper::Emitted(_) => (),
            other_item => panic!("el flujo activo debía emitir audio: {other_item:?}"),
        }
    }
    // Only the silence before the voice is missing.
    let (opening, voice) = complete_item.split_at(complete_item.len() - heard.len());
    assert!(opening.iter().all(|sample| sample.abs() <= 0.004));
    let same = |(a, b): (&f32, &f32)| (a - b).abs() <= 1.0e-5;
    assert!(heard.iter().zip(voice).all(same));
    println!(
        "Piper Daniela: {} muestras continuas con ajuste de tramos y {} de silencio inicial omitidas",
        heard.len(),
        opening.len()
    );
    Ok(())
}
