#![allow(clippy::unwrap_used)]

use super::{BlockPcm, ErrorSending, PCM_FRAMES, PCM_SAMPLES, SAMPLES_PER_FRAME, create_pcm};
use concurrency::CounterGeneration;

#[test]
fn partial_reads_preserve_limit_and_wraparound_order() {
    let (mut output_writer, mut reader) = create_pcm().unwrap();
    let mark = CounterGeneration::new_item().current_item();
    let mut block_segment = BlockPcm {
        samples: [1.0; SAMPLES_PER_FRAME],
        mark,
        startup_state: Some(1),
    };
    output_writer.transmit_message(&block_segment).unwrap();
    block_segment.startup_state = None;
    block_segment.samples.fill(2.0);
    for _ in 1..PCM_FRAMES {
        output_writer.transmit_message(&block_segment).unwrap();
    }
    assert_eq!(output_writer.pending_items(mark), PCM_SAMPLES as u64);
    assert_eq!(
        output_writer.transmit_message(&block_segment),
        Err(ErrorSending::Filled(()))
    );
    let mut first_entry = [0.0];
    assert_eq!(reader.read_from(&mut first_entry, mark).unwrap(), 1);
    assert_eq!(first_entry, [1.0]);
    assert_eq!(reader.take_start(), Some(1));
    assert_eq!(
        output_writer.transmit_message(&block_segment),
        Err(ErrorSending::Filled(()))
    );

    let mut remainder = [0.0; SAMPLES_PER_FRAME - 1];
    assert_eq!(
        reader.read_from(&mut remainder, mark).unwrap(),
        remainder.len()
    );
    assert_eq!(remainder, [1.0; SAMPLES_PER_FRAME - 1]);
    assert_eq!(reader.take_start(), None);
    block_segment.samples.fill(3.0);
    output_writer.transmit_message(&block_segment).unwrap();
    let mut destination = vec![0.0; PCM_SAMPLES];
    assert_eq!(
        reader.read_from(&mut destination, mark).unwrap(),
        PCM_SAMPLES
    );
    let (preceding, last_item) = destination.split_at(PCM_SAMPLES - SAMPLES_PER_FRAME);
    assert!(
        preceding
            .iter()
            .all(|&demonstration| demonstration.to_bits() == 2.0_f32.to_bits())
    );
    assert_eq!(last_item, [3.0; SAMPLES_PER_FRAME]);
    assert_eq!(output_writer.pending_items(mark), 0);
}

#[test]
fn discards_stale_frame_published_after_cutoff_without_announcement() {
    let (mut output_writer, mut reader) = create_pcm().unwrap();
    let counter = CounterGeneration::new_item();
    let old_item = counter.current_item();
    let new_instance = counter.move_ahead().unwrap();
    reader.discard_obsolete(new_instance);

    let delayed = BlockPcm {
        samples: [1.0; SAMPLES_PER_FRAME],
        mark: old_item,
        startup_state: Some(1),
    };
    output_writer.transmit_message(&delayed).unwrap();
    let mut destination = [0.0; 3];
    assert_eq!(reader.read_from(&mut destination, new_instance).unwrap(), 0);
    assert_eq!(destination, [0.0; 3]);
    assert_eq!(reader.take_start(), None);

    let current_state = BlockPcm {
        samples: [2.0; SAMPLES_PER_FRAME],
        mark: new_instance,
        startup_state: Some(1),
    };
    output_writer.transmit_message(&current_state).unwrap();
    assert_eq!(
        reader.read_from(&mut destination, new_instance).unwrap(),
        destination.len()
    );
    assert_eq!(destination, [2.0; 3]);
    assert_eq!(reader.take_start(), Some(1));
}

#[test]
fn failure_follows_pcm_and_does_not_hide_next_command() {
    use super::{ErrorPiperEngine, MessagePcm};
    let (mut output_writer, mut reader) = create_pcm().unwrap();
    let mark = CounterGeneration::new_item().current_item();
    let block_segment = BlockPcm {
        samples: [1.0; SAMPLES_PER_FRAME],
        mark,
        startup_state: Some(1),
    };
    output_writer.transmit_message(&block_segment).unwrap();
    assert!(
        output_writer
            .send_failure(MessagePcm::Failure {
                mark,
                error: ErrorPiperEngine::AnnouncementFailed {
                    id: 1,
                    source_object: Box::new(ErrorPiperEngine::Model)
                }
            })
            .is_ok()
    );
    let following = BlockPcm {
        samples: [2.0; SAMPLES_PER_FRAME],
        mark,
        startup_state: Some(1),
    };
    output_writer.transmit_message(&following).unwrap();
    let mut half = [0.0; SAMPLES_PER_FRAME / 2];
    assert_eq!(reader.read_from(&mut half, mark).unwrap(), half.len());
    let mut large = [0.0; SAMPLES_PER_FRAME];
    assert_eq!(reader.read_from(&mut large, mark).unwrap(), half.len());
    assert!(
        large[..half.len()]
            .iter()
            .all(|&input_value| input_value.to_bits() == 1.0_f32.to_bits())
    );
    assert!(
        matches!(reader.read_from(&mut large, mark), Err(ErrorPiperEngine::AnnouncementFailed { id: 1, source_object }) if matches!(*source_object, ErrorPiperEngine::Model))
    );
    assert_eq!(reader.read_from(&mut large, mark).unwrap(), large.len());
    assert!(
        large
            .iter()
            .all(|&input_value| input_value.to_bits() == 2.0_f32.to_bits())
    );
}

#[test]
fn no_pcm_reports_status_and_cutoff_discards_stale_terminal() {
    use super::{ErrorPiperEngine, MessagePcm};
    let (mut output_writer, mut reader) = create_pcm().unwrap();
    let generations = CounterGeneration::new_item();
    let old_item = generations.current_item();
    assert!(
        output_writer
            .send_failure(MessagePcm::Failure {
                mark: old_item,
                error: ErrorPiperEngine::AnnouncementFailed {
                    id: 1,
                    source_object: Box::new(ErrorPiperEngine::WithoutPcm)
                }
            })
            .is_ok()
    );
    let mut destination = [0.0; 1];
    assert!(
        matches!(reader.read_from(&mut destination, old_item), Err(ErrorPiperEngine::AnnouncementFailed { id: 1, source_object }) if matches!(*source_object, ErrorPiperEngine::WithoutPcm))
    );
    assert!(
        output_writer
            .send_failure(MessagePcm::Failure {
                mark: old_item,
                error: ErrorPiperEngine::AnnouncementFailed {
                    id: 2,
                    source_object: Box::new(ErrorPiperEngine::Model)
                }
            })
            .is_ok()
    );
    let new_instance = generations.move_ahead().unwrap();
    reader.discard_obsolete(new_instance);
    assert_eq!(reader.read_from(&mut destination, new_instance).unwrap(), 0);
}

#[test]
fn identified_starts_split_commands_and_preserve_partial_input() {
    let (mut output_writer, mut reader) = create_pcm().unwrap();
    reader.separate_commands(true);
    let mark = CounterGeneration::new_item().current_item();
    for (id, input_value) in [(7, 1.0), (8, 2.0)] {
        output_writer
            .transmit_message(&BlockPcm {
                samples: [input_value; SAMPLES_PER_FRAME],
                mark,
                startup_state: Some(id),
            })
            .unwrap();
    }
    let mut output_result = [0.0; SAMPLES_PER_FRAME * 2];
    assert_eq!(
        reader.read_from(&mut output_result, mark).unwrap(),
        SAMPLES_PER_FRAME
    );
    assert_eq!(reader.take_start(), Some(7));
    assert_eq!(reader.read_from(&mut output_result[..1], mark).unwrap(), 1);
    assert_eq!(reader.take_start(), Some(8));
    assert_eq!(
        reader.read_from(&mut output_result, mark).unwrap(),
        SAMPLES_PER_FRAME - 1
    );
    assert_eq!(reader.take_start(), None);
}

#[test]
fn continuing_without_start_query_preserves_latest_state() {
    let (mut output_writer, mut reader) = create_pcm().unwrap();
    reader.separate_commands(true);
    let mark = CounterGeneration::new_item().current_item();
    for id in [7, 8] {
        output_writer
            .transmit_message(&BlockPcm {
                samples: [1.0; SAMPLES_PER_FRAME],
                mark,
                startup_state: Some(id),
            })
            .unwrap();
    }
    let mut output_result = [0.0; SAMPLES_PER_FRAME * 2];
    assert_eq!(
        reader.read_from(&mut output_result, mark).unwrap(),
        SAMPLES_PER_FRAME
    );
    assert_eq!(
        reader.read_from(&mut output_result, mark).unwrap(),
        SAMPLES_PER_FRAME
    );
    assert_eq!(reader.take_start(), Some(8));
    assert_eq!(reader.take_start(), None);
}

#[test]
fn normal_reading_mixes_commands_and_remembers_last_start() {
    let (mut output_writer, mut reader) = create_pcm().unwrap();
    let mark = CounterGeneration::new_item().current_item();
    for id in [7, 8] {
        output_writer
            .transmit_message(&BlockPcm {
                samples: [1.0; SAMPLES_PER_FRAME],
                mark,
                startup_state: Some(id),
            })
            .unwrap();
    }
    let mut output_result = [0.0; SAMPLES_PER_FRAME * 2];
    assert_eq!(
        reader.read_from(&mut output_result, mark).unwrap(),
        output_result.len()
    );
    assert_eq!(reader.take_start(), Some(8));
}
