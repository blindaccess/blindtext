//! Selection and publication of precomputed Daniela clips.

use std::fmt::Write as _;
use std::path::Path;

use domain::TextFixed;

use crate::package_daniela::{ClipDaniela, PackageDaniela};
use crate::piper::SAMPLES_PER_FRAME;

use super::pcm_settings::{Destination, Setting, emit_clip};
use super::{ErrorPiperEngine, Order, StateThread};

pub(super) fn load_data(file_path: Option<&Path>, frequency: u32) -> Option<PackageDaniela> {
    let file_path = file_path?;
    if frequency != ClipDaniela::FREQUENCY_HZ {
        eprintln!(
            "paquete Daniela {}: frecuencia incompatible",
            file_path.display()
        );
        return None;
    }
    match PackageDaniela::open_resource(file_path) {
        Ok(bundle) => Some(bundle),
        Err(error) => {
            eprintln!(
                "paquete Daniela {}: {error}. Se continúa con la síntesis.",
                file_path.display(),
            );
            None
        }
    }
}

/// Returns None when the order must be synthesized.
pub(super) fn publish_value(
    bundle: Option<&PackageDaniela>,
    order: &Order,
    current_status: &mut StateThread<'_>,
    setting: Option<&mut Setting>,
) -> Option<Result<(), ErrorPiperEngine>> {
    let (bundle, keycode) = bundle.zip(order.clip)?;
    let mut spoken_text = TextFixed::<16>::new_item();
    if write!(&mut spoken_text, "{keycode}").is_err()
        || spoken_text.is_empty()
        || spoken_text.trimmed()
    {
        return None;
    }
    let clip = bundle.search_key(spoken_text.as_str())?;
    emit(clip.samples(), order, current_status, setting)
}

fn emit(
    samples: impl ExactSizeIterator<Item = f32>,
    order: &Order,
    current_status: &mut StateThread<'_>,
    setting: Option<&mut Setting>,
) -> Option<Result<(), ErrorPiperEngine>> {
    if samples.len() == 0 || !samples.len().is_multiple_of(SAMPLES_PER_FRAME) {
        return None;
    }
    Some(emit_clip(
        samples,
        Destination::new_item(current_status, order),
        setting,
    ))
}

#[cfg(test)]
mod test_suite {
    use super::*;
    use crate::piper_engine::pcm::create_pcm;
    use crate::piper_engine::replacement::Replaced;
    use concurrency::CounterGeneration;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, AtomicU64};

    #[test]
    fn publishes_clip_id_and_rejects_incomplete_frame() {
        let (mut output_writer, mut reader) = create_pcm().unwrap();
        let generations = CounterGeneration::new_item();
        let mark = generations.current_item();
        let order = Order::blank(9, mark);
        let mut current_status = StateThread {
            pcm: &mut output_writer,
            generations: &generations,
            replaced: &Replaced::default(),
            serving: 0,
            processed_item: &AtomicU64::new(0),
            consumer: &OnceLock::new(),
            closed_item: &AtomicBool::new(false),
        };
        assert!(emit([1.0].into_iter(), &order, &mut current_status, None).is_none());
        assert_eq!(current_status.pcm.written_records(), 0);
        let pcm = [0.25; SAMPLES_PER_FRAME * 2];
        assert!(matches!(
            emit(pcm.into_iter(), &order, &mut current_status, None),
            Some(Ok(()))
        ));
        let mut output_result = [0.0; SAMPLES_PER_FRAME * 2];
        assert_eq!(
            reader.read_from(&mut output_result, mark).unwrap(),
            pcm.len()
        );
        assert_eq!(output_result, pcm);
        assert_eq!(reader.take_start(), Some(9));
    }
}
