//! reserve check of the pure mechanisms, outside a real callback.

#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used)]

use concurrency::{CounterGeneration, Reading, create_ring};
use ffi_linux::{AllocatorCounter, count_reservations};
use infrastructure_audio::{ChannelMix, FadeCutoff, blend};
use std::hint::black_box;

#[global_allocator]
static ALLOCATOR: AllocatorCounter = AllocatorCounter;

#[test]
fn control_detects_allocation_while_mechanisms_do_not_allocate() {
    let (_, control) = count_reservations(|| black_box(vec![0_u8; 4096]));
    assert!(control > 0);
    let (mut producer, mut consumer) = create_ring(3).unwrap();
    let counter = CounterGeneration::new_item();
    let mut fade = FadeCutoff::without_cutoff();
    let audio_channel = ChannelMix::new_item(0.5, 0.0).unwrap();
    let voice = [0.5; 16];
    let sounds = [0.25; 16];
    let mut output_result = [0.0; 32];
    let (correct, reservations) = count_reservations(|| {
        let mut correct = true;
        for input_value in 0..1000 {
            correct &= producer.transmit_message(black_box(input_value)).is_ok();
            correct &= consumer.receive() == Reading::Element(input_value);
            correct &= counter
                .move_ahead()
                .is_some_and(|mark| counter.is_current_item(mark));
            fade.launch(16);
            correct &= blend(
                &voice,
                &sounds,
                &mut output_result,
                audio_channel,
                audio_channel,
                &mut fade,
            )
            .is_ok();
            fade.resume();
        }
        black_box(output_result);
        correct
    });
    assert!(correct);
    assert_eq!(reservations, 0);
}

/// the summary expected from a `procesar` without disconnection.
fn summary(
    copied_items: usize,
    dropped_items: usize,
    first_no_null: Option<usize>,
    generation_changed: bool,
) -> infrastructure_audio::SummaryAudio {
    infrastructure_audio::SummaryAudio {
        copied_items,
        dropped_items,
        disconnected: false,
        first_no_null,
        generation_changed,
    }
}

#[test]
fn prepared_audio_stream_cuts_discards_and_resumes_without_reservations() {
    use application_layer::AudioOutput;
    use infrastructure_audio::create_stream_audio;

    let (control, mut producer, mut processor) = create_stream_audio::<4>(3).unwrap();
    let mark_initial = control.current_item().unwrap();
    let prepared = producer.prepare_generation(&mark_initial).is_ok();
    assert!(prepared);

    // the transport copies samples: its exact representation is compared, without arithmetic.
    let samples_previous = [0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8];
    let samples_new = [0.9, 1.0, 1.1, 1.2];
    let mut output_partial = [0.0; 2];
    let mut output_obsolete = [1.0; 8];
    let mut output_new = [0.0; 4];

    let (correct, reservations) = count_reservations(|| {
        let mut correct = true;
        correct &= producer
            .author(black_box(&samples_previous))
            .is_ok_and(|accepted_items| accepted_items == samples_previous.len());

        let partial = processor.execute_processing(&mut output_partial);
        correct &= partial == summary(2, 0, Some(0), false);
        correct &= output_partial.map(f32::to_bits) == [0.1_f32, 0.2].map(f32::to_bits);

        correct &= producer.cut_off().is_ok();
        correct &= producer.cut_off().is_ok();
        let dropped_items = processor.execute_processing(&mut output_obsolete);
        correct &= dropped_items == summary(0, 6, None, true);
        correct &= output_obsolete.map(f32::to_bits) == [0_u32; 8];

        if let Ok(mark_new) = control.cut_off() {
            correct &= producer.prepare_generation(&mark_new).is_ok();
        } else {
            correct = false;
        }
        correct &= producer
            .author(black_box(&samples_new))
            .is_ok_and(|accepted_items| accepted_items == samples_new.len());
        let new_instance = processor.execute_processing(&mut output_new);
        correct &= new_instance == summary(samples_new.len(), 0, Some(0), true);
        correct &= output_new.map(f32::to_bits) == samples_new.map(f32::to_bits);
        black_box((output_partial, output_obsolete, output_new));
        correct
    });

    assert!(correct);
    assert_eq!(reservations, 0);
}

#[test]
fn preloaded_sounds_are_queried_and_played_without_allocations() {
    use application_layer::AudioOutput;
    use infrastructure_audio::{BenchmarkSounds, create_stream_audio};
    let benchmark = BenchmarkSounds::new_instance(48_000).unwrap();
    let names = ["inicio", "fin", "error", "limite", "espera"];
    let addresses =
        names.map(|object_name| benchmark.retrieve_value(object_name).unwrap().as_ptr());
    let (control, mut producer, mut processor) = create_stream_audio::<64>(256).unwrap();
    let mut output_result = [0.0; 64];
    let (_, positive) = count_reservations(|| black_box(vec![0_u8; 4096]));
    assert!(positive > 0);
    let (correct, reservations) = count_reservations(|| {
        let mut correct = benchmark.retrieve_value(black_box("desconocido")).is_none();
        for (item_index, object_name) in names.iter().enumerate() {
            let Some(samples) = benchmark.retrieve_value(black_box(object_name)) else {
                return false;
            };
            correct &= samples.as_ptr() == addresses[item_index];
            let Ok(mark) = control.cut_off() else {
                return false;
            };
            correct &= producer.prepare_generation(&mark).is_ok();
            correct &= producer
                .author(samples)
                .is_ok_and(|quantity| quantity == samples.len());
            let mut cursor = 0;
            while cursor < samples.len() {
                let quantity = (samples.len() - cursor).min(output_result.len());
                let summary = processor.execute_processing(&mut output_result[..quantity]);
                correct &= summary.copied_items == quantity && summary.dropped_items == 0;
                correct &= output_result[..quantity] == samples[cursor..cursor + quantity];
                cursor += quantity;
            }
            correct &= processor
                .execute_processing(&mut output_result)
                .copied_items
                == 0;
            correct &= output_result
                .iter()
                .all(|demonstration| *demonstration == 0.0);
        }
        black_box(correct)
    });
    assert!(correct);
    assert_eq!(reservations, 0);
}
