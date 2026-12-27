//! Reinjection exclusively between our own uinput keyboards, initially neutral.
#![forbid(unsafe_code)]
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
#[path = "support/virtual_keyboards.rs"]
mod virtual_keyboards;
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
#[global_allocator]
static ALLOCATOR: ffi_linux::AllocatorCounter = ffi_linux::AllocatorCounter;

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod linux {
    use crate::virtual_keyboards::{
        Outcome, check_descriptor_closed, failure, file_path, make, open_monotonic, receive,
        transmit_message, wait_node, wait_removal,
    };
    use ffi_linux::{
        Errno, ErrorReadingInput, EventInputRaw, KeyboardVirtual, StateKeyVirtual,
        count_reservations,
    };
    use infrastructure_input::{
        ErrorReinjection, PolicyReinjection, ProgressReinjection, ReinjectorKeyboard,
    };
    use std::os::fd::{AsFd, AsRawFd};
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    pub(super) fn execute() -> Outcome<()> {
        // No keyboard is searched for by name, capabilities or arbitrary index.
        let object_name = format!(
            "blindtext-reinyeccion-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        );
        let codes: Vec<u16> = (1..=31).chain([42, 48]).collect();
        let mut source_object = make(&format!("{object_name}-fuente"), &codes)?;
        let source_path = file_path(&source_object);
        let index_source = wait_node(&source_path)?;
        let mut observer_source = open_monotonic(index_source)?;

        let output_result = make(&format!("{object_name}-destino"), &codes)?;
        let path_output = file_path(&output_result);
        let index_output = wait_node(&path_output)?;
        // Capturing before emitting allows observing without injecting into the desktop.
        let mut observer_output = open_monotonic(index_output)?.capture_record()?;
        let capture = open_monotonic(index_source)?.capture_record()?;
        let descriptor_capture = capture.as_fd().as_raw_fd();
        let descriptor_output = output_result.as_fd().as_raw_fd();
        let policy = PolicyReinjection::new_instance(&[30])?;
        let mut reinjector =
            ReinjectorKeyboard::from_source_in_idle(capture, output_result, policy)?;

        assert_eq!(
            reinjector
                .descriptor_input()
                .map(|descriptor| descriptor.as_raw_fd()),
            Some(descriptor_capture)
        );

        // The positive control shows that the counter is active on this thread.
        let (_, control) = count_reservations(|| std::hint::black_box(vec![0_u8; 4096]));
        assert!(control > 0, "el control positivo no detectó reservas");
        let sequence_chain = [
            (30, StateKeyVirtual::PressedKey),
            (30, StateKeyVirtual::ReleasedResource),
            (42, StateKeyVirtual::PressedKey),
            (48, StateKeyVirtual::PressedKey),
            (48, StateKeyVirtual::Repeated),
            (48, StateKeyVirtual::ReleasedResource),
            (42, StateKeyVirtual::ReleasedResource),
        ];
        for (source_code, current_status) in sequence_chain {
            transmit_message(&mut source_object, source_code, current_status)?;
        }
        let turns = exhaust(&mut reinjector)?;
        let events = receive::<10>(&mut observer_output)?;
        let expected_values = [
            (1, 42, 1),
            (0, 0, 0),
            (1, 48, 1),
            (0, 0, 0),
            (1, 48, 2),
            (0, 0, 0),
            (1, 48, 0),
            (0, 0, 0),
            (1, 42, 0),
            (0, 0, 0),
        ];
        for (input_event, anticipated) in events.iter().zip(expected_values) {
            assert_eq!(
                (
                    input_event.value_type,
                    input_event.source_code,
                    input_event.input_value
                ),
                anticipated
            );
        }
        let mut remaining_excess = [EventInputRaw::default(); 64];
        assert_eq!(
            observer_output.read_from(&mut remaining_excess),
            Err(ErrorReadingInput::Platform(Errno::AGAIN)),
            "el destino recibió eventos adicionales"
        );
        assert_eq!(
            observer_source.read_from(&mut remaining_excess),
            Err(ErrorReadingInput::Platform(Errno::AGAIN)),
            "la captura dejó pasar eventos de la fuente"
        );

        // Normal close: removal from the target, without asserting synthesized releases.
        reinjector.shut();
        assert!(reinjector.descriptor_input().is_none());
        check_descriptor_closed(descriptor_capture);
        check_descriptor_closed(descriptor_output);
        wait_removal(&path_output)?;
        drop(observer_output);
        // The source stays alive and can be captured again, without child processes.
        drop(open_monotonic(index_source)?.capture_record()?);

        check_destination_rejected(&object_name, index_source, &codes)?;
        check_shutdown_retained(&object_name, index_source, &mut source_object, &codes)?;
        check_withdrawal_source(&object_name, index_source, source_object, &codes)?;
        wait_removal(&source_path)?;
        println!(
            "reinyección propia: filtro a, shift+b con repetición, 10 eventos exactos y cero reservas del motor comprobados ({turns} turnos)"
        );
        println!(
            "captura exclusiva, cierre/Drop con tecla retenida, retiro de fuente, cierre de FD y rechazo de capacidades insuficientes comprobados"
        );
        Ok(())
    }

    fn check_destination_rejected(
        object_name: &str,
        index_source: u32,
        codes: &[u16],
    ) -> Outcome<()> {
        for pending in [false, true] {
            let keycaps = if pending { codes } else { &[1] };
            let mut output_result = make(&format!("{object_name}-rechazo-{pending}"), keycaps)?;
            let path_output = file_path(&output_result);
            let _ = wait_node(&path_output)?;
            if pending {
                output_result.enqueue_key(48, StateKeyVirtual::PressedKey)?;
            }
            let descriptor_output = output_result.as_fd().as_raw_fd();
            let capture = open_monotonic(index_source)?.capture_record()?;
            let descriptor_capture = capture.as_fd().as_raw_fd();
            let policy = PolicyReinjection::new_instance(&[30])?;
            let outcome = ReinjectorKeyboard::from_source_in_idle(capture, output_result, policy);
            let anticipated = if pending {
                ErrorReinjection::OutputWithDataPending
            } else {
                ErrorReinjection::DestinationIncomplete { source_code: 2 }
            };
            assert!(
                matches!(&outcome, Err(error) if *error == anticipated),
                "rechazo incorrecto: {outcome:?}"
            );
            drop(outcome);
            check_descriptor_closed(descriptor_capture);
            check_descriptor_closed(descriptor_output);
            wait_removal(&path_output)?;
            drop(open_monotonic(index_source)?.capture_record()?);
        }
        Ok(())
    }

    fn exhaust(reinjector: &mut ReinjectorKeyboard) -> Outcome<usize> {
        let upper_bound = Instant::now() + Duration::from_secs(3);
        for turn in 1..=4096 {
            let (progress, reservations) = count_reservations(|| reinjector.move_ahead());
            assert_eq!(reservations, 0, "el motor reservó memoria Rust");
            if progress? == ProgressReinjection::WithoutData {
                return Ok(turn);
            }
            if Instant::now() >= upper_bound {
                break;
            }
            std::thread::yield_now();
        }
        Err(failure("prueba.presupuesto_agotado").into())
    }

    fn check_shutdown_retained(
        object_name: &str,
        item_index: u32,
        source_object: &mut KeyboardVirtual,
        codes: &[u16],
    ) -> Outcome<()> {
        for explicit_value in [false, true] {
            let output_result = make(&format!("{object_name}-retenida-{explicit_value}"), codes)?;
            let path_output = file_path(&output_result);
            let mut observer = open_monotonic(wait_node(&path_output)?)?.capture_record()?;
            let capture = open_monotonic(item_index)?.capture_record()?;
            let descriptor_capture = capture.as_fd().as_raw_fd();
            let descriptor_output = output_result.as_fd().as_raw_fd();
            let mut engine = ReinjectorKeyboard::from_source_in_idle(
                capture,
                output_result,
                PolicyReinjection::new_instance(&[])?,
            )?;
            transmit_message(source_object, 48, StateKeyVirtual::PressedKey)?;
            exhaust(&mut engine)?;
            let events = receive::<2>(&mut observer)?;
            assert_eq!(
                (
                    events[0].value_type,
                    events[0].source_code,
                    events[0].input_value
                ),
                (1, 48, 1)
            );
            assert_eq!(
                (
                    events[1].value_type,
                    events[1].source_code,
                    events[1].input_value
                ),
                (0, 0, 0)
            );
            if explicit_value {
                engine.shut();
            }
            drop(engine);
            check_descriptor_closed(descriptor_capture);
            check_descriptor_closed(descriptor_output);
            wait_removal(&path_output)?;
            // Restore our own source under another capture, without touching the desktop.
            let guard = open_monotonic(item_index)?.capture_record()?;
            transmit_message(source_object, 48, StateKeyVirtual::ReleasedResource)?;
            drop(guard);
        }
        Ok(())
    }

    fn check_withdrawal_source(
        object_name: &str,
        item_index: u32,
        mut source_object: KeyboardVirtual,
        codes: &[u16],
    ) -> Outcome<()> {
        let output_result = make(&format!("{object_name}-retiro"), codes)?;
        let path_output = file_path(&output_result);
        let mut observer = open_monotonic(wait_node(&path_output)?)?.capture_record()?;
        let capture = open_monotonic(item_index)?.capture_record()?;
        let descriptor_capture = capture.as_fd().as_raw_fd();
        let descriptor_output = output_result.as_fd().as_raw_fd();
        let mut engine = ReinjectorKeyboard::from_source_in_idle(
            capture,
            output_result,
            PolicyReinjection::new_instance(&[])?,
        )?;
        transmit_message(&mut source_object, 48, StateKeyVirtual::PressedKey)?;
        exhaust(&mut engine)?;
        let _ = receive::<2>(&mut observer)?;
        source_object.release_resource()?;
        assert!(matches!(
            engine.move_ahead(),
            Err(ErrorReinjection::Reading(ErrorReadingInput::Platform(
                Errno::NODEV
            )))
        ));
        check_descriptor_closed(descriptor_capture);
        check_descriptor_closed(descriptor_output);
        wait_removal(&path_output)?;
        assert_eq!(engine.move_ahead(), Err(ErrorReinjection::ClosedItem));
        Ok(())
    }
}

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}

#[cfg(not(all(target_os = "linux", target_pointer_width = "64")))]
fn main() {}
