use std::num::NonZeroUsize;

use infrastructure_speech::piper::{
    ConfigurationPiper, DecoderPiper, ErrorDecoderPiper, LatentPiper, SegmentPiper,
};

pub(super) const MARGIN: usize = 13;
const JUMP: usize = 256;
const ERROR_MAXIMUM: f32 = 1.0e-5;

pub(super) fn inspect_state(
    decoder: &DecoderPiper<'_>,
    latent: &LatentPiper<'_>,
    complete_item: &[f32],
    configuration: &ConfigurationPiper,
    area: &mut [f32],
) -> Result<(), Box<dyn std::error::Error>> {
    let form = latent.form();
    assert_eq!(complete_item.len(), form.pictures * JUMP);
    let first_entry = SegmentPiper {
        startup_state: 0,
        pictures: NonZeroUsize::MIN,
    };
    let rejection = decoder.decode_segment(latent, first_entry, &mut [], |_| {
        panic!("un área vacía no debe entregar PCM")
    });
    assert!(matches!(
        rejection,
        Err(ErrorDecoderPiper::AreaInsufficient { .. })
    ));
    for width in [1, 7, 16] {
        let pictures = NonZeroUsize::new(width).ok_or("tramo vacío")?;
        let error = compare_chunks(decoder, latent, complete_item, pictures, area)?;
        assert!(
            error <= ERROR_MAXIMUM,
            "error máximo de un tramo de {width} cuadros: {error:e}"
        );
        println!("Piper Daniela: tramo={width} margen={MARGIN} error_abs_max={error:e}");
    }
    super::audio_stream::inspect_state(decoder, latent, configuration, area)?;
    super::audio_stream::check_continuity(decoder, latent, configuration, area, complete_item)
}

fn compare_chunks(
    decoder: &DecoderPiper<'_>,
    latent: &LatentPiper<'_>,
    complete_item: &[f32],
    pictures: NonZeroUsize,
    area: &mut [f32],
) -> Result<f32, ErrorDecoderPiper> {
    let mut error = 0_f32;
    let total = latent.form().pictures;
    for startup_state in (0..total).step_by(pictures.get()) {
        let final_segment = (startup_state + pictures.get()).min(total);
        let previous = &complete_item[startup_state * JUMP..final_segment * JUMP];
        let range_segment = SegmentPiper {
            startup_state,
            pictures,
        };
        let difference = decoder.decode_segment(latent, range_segment, area, |pcm| {
            assert_eq!(pcm.len(), previous.len());
            assert!(pcm.iter().all(|demonstration| demonstration.is_finite()));
            pcm.iter()
                .zip(previous)
                .fold(0_f32, |greatest, (a, b)| greatest.max((a - b).abs()))
        })?;
        error = error.max(difference);
    }
    Ok(error)
}
