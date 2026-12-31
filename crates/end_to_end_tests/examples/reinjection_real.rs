//! Reinjection exclusively between our own uinput keyboards, initially neutral.
#![forbid(unsafe_code)]
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
#[global_allocator]
static ALLOCATOR: ffi_linux::AllocatorCounter = ffi_linux::AllocatorCounter;

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
#[path = "support/virtual_keyboards.rs"]
mod virtual_keyboards;

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod linux {
    use crate::virtual_keyboards::{
        Outcome, Published, SYNC, check_counter, check_descriptor_closed, check_drained, failure,
        open_monotonic, raw, receive, unique_name, wait_removal,
    };
    use ffi_linux::StateKeyVirtual::{PressedKey, ReleasedResource, Repeated};
    use ffi_linux::{CaptureInput, Errno, ErrorReadingInput, count_reservations};
    use infrastructure_input::{
        ErrorReinjection, PolicyReinjection, ProgressReinjection, ReinjectorKeyboard,
    };
    use std::os::fd::{AsFd, AsRawFd};
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    pub(super) fn execute() -> Outcome<()> {
        // No keyboard is searched for by name, capabilities or arbitrary index.
        let name = unique_name("blindtext-reinyeccion")?;
        let codes: Vec<u16> = (1..=31).chain([42, 48]).collect();
        let mut source = Published::new(&format!("{name}-fuente"), &codes)?;
        check_counter();
        let turns = check_filter(&name, &mut source, &codes)?;
        for with_pending in [false, true] {
            check_destination_rejected(&name, &source, &codes, with_pending)?;
        }
        for is_closed in [false, true] {
            check_shutdown_retained(&name, &mut source, &codes, is_closed)?;
        }
        check_withdrawal_source(&name, source, &codes)?;
        println!(
            "reinyección propia: filtro a, shift+b con repetición, 10 eventos exactos y cero reservas del motor comprobados ({turns} turnos)"
        );
        println!(
            "captura exclusiva, cierre/Drop con tecla retenida, retiro de fuente, cierre de FD y rechazo de capacidades insuficientes comprobados"
        );
        Ok(())
    }

    /// A reinjector between the source and a keyboard of its own, and who sees what comes out.
    struct Route {
        reinjector: ReinjectorKeyboard,
        observer: CaptureInput,
        ends: Ends,
    }

    /// What has to be closed when a reinjector ends.
    struct Ends {
        capture: i32,
        output: i32,
        path_output: PathBuf,
    }

    impl Route {
        fn new(name: &str, source: &Published, codes: &[u16], filtered: &[u16]) -> Outcome<Self> {
            let output = Published::new(name, codes)?;
            // Capturing before emitting allows observing without injecting into the desktop.
            let observer = output.capture()?;
            let capture = source.capture()?;
            let ends = Ends {
                capture: capture.as_fd().as_raw_fd(),
                output: output.keyboard.as_fd().as_raw_fd(),
                path_output: output.path,
            };
            let policy = PolicyReinjection::new(filtered)?;
            let reinjector =
                ReinjectorKeyboard::from_source_in_idle(capture, output.keyboard, policy)?;
            Ok(Self {
                reinjector,
                observer,
                ends,
            })
        }

        /// The press of a letter goes from the source to the output.
        fn press(&mut self, source: &mut Published) -> Outcome<()> {
            source.send(48, PressedKey)?;
            exhaust(&mut self.reinjector)?;
            let events = receive::<2>(&mut self.observer)?;
            assert_eq!(events.each_ref().map(raw), [(1, 48, 1), SYNC]);
            Ok(())
        }
    }

    impl Ends {
        fn check_closed(&self) -> Outcome<()> {
            check_descriptor_closed(self.capture);
            check_descriptor_closed(self.output);
            wait_removal(&self.path_output)
        }
    }

    /// The filtered letter does not come out, and the others do, with their repetitions.
    fn check_filter(name: &str, source: &mut Published, codes: &[u16]) -> Outcome<usize> {
        let mut observer_source = open_monotonic(source.index)?;
        let mut route = Route::new(&format!("{name}-destino"), source, codes, &[30])?;
        let descriptor = route.reinjector.descriptor_input();
        assert_eq!(
            descriptor.map(|descriptor| descriptor.as_raw_fd()),
            Some(route.ends.capture)
        );
        let turns = check_exact_events(&mut route, source)?;
        check_drained(&mut observer_source, "prueba.fuente_no_capturada")?;

        // Normal close: removal from the target, without asserting synthesized releases.
        route.reinjector.shut();
        assert!(route.reinjector.descriptor_input().is_none());
        route.ends.check_closed()?;
        // The source stays alive and can be captured again, without child processes.
        drop(source.capture()?);
        Ok(turns)
    }

    fn check_exact_events(route: &mut Route, source: &mut Published) -> Outcome<usize> {
        let sent = [
            (30, PressedKey),
            (30, ReleasedResource),
            (42, PressedKey),
            (48, PressedKey),
            (48, Repeated),
            (48, ReleasedResource),
            (42, ReleasedResource),
        ];
        for (code, state) in sent {
            source.send(code, state)?;
        }
        let turns = exhaust(&mut route.reinjector)?;
        let events = receive::<10>(&mut route.observer)?;
        let keys = [(1, 42, 1), (1, 48, 1), (1, 48, 2), (1, 48, 0), (1, 42, 0)];
        let expected = keys.map(|key| [key, SYNC]);
        assert_eq!(events.each_ref().map(raw), *expected.as_flattened());
        check_drained(&mut route.observer, "prueba.destino_con_eventos_de_mas")?;
        Ok(turns)
    }

    /// An output without the keys of the source, or with something pending, is refused.
    fn check_destination_rejected(
        name: &str,
        source: &Published,
        codes: &[u16],
        with_pending: bool,
    ) -> Outcome<()> {
        let keys = if with_pending { codes } else { &[1] };
        let mut output = Published::new(&format!("{name}-rechazo-{with_pending}"), keys)?;
        let expected = if with_pending {
            output.keyboard.enqueue_key(48, PressedKey)?;
            ErrorReinjection::OutputWithDataPending
        } else {
            ErrorReinjection::DestinationIncomplete { source_code: 2 }
        };
        let capture = source.capture()?;
        let ends = Ends {
            capture: capture.as_fd().as_raw_fd(),
            output: output.keyboard.as_fd().as_raw_fd(),
            path_output: output.path,
        };
        let policy = PolicyReinjection::new(&[30])?;
        let outcome = ReinjectorKeyboard::from_source_in_idle(capture, output.keyboard, policy);
        assert!(
            matches!(&outcome, Err(error) if *error == expected),
            "rechazo incorrecto: {outcome:?}"
        );
        drop(outcome);
        ends.check_closed()?;
        drop(source.capture()?);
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

    /// Closing, or only dropping, frees everything also with a key down.
    fn check_shutdown_retained(
        name: &str,
        source: &mut Published,
        codes: &[u16],
        is_closed: bool,
    ) -> Outcome<()> {
        let mut route = Route::new(&format!("{name}-retenida-{is_closed}"), source, codes, &[])?;
        route.press(source)?;
        if is_closed {
            route.reinjector.shut();
        }
        drop(route.reinjector);
        route.ends.check_closed()?;
        // Restore our own source under another capture, without touching the desktop.
        let guard = source.capture()?;
        source.send(48, ReleasedResource)?;
        drop(guard);
        Ok(())
    }

    /// The reinjector ends by itself when its source goes.
    fn check_withdrawal_source(name: &str, mut source: Published, codes: &[u16]) -> Outcome<()> {
        let mut route = Route::new(&format!("{name}-retiro"), &source, codes, &[])?;
        route.press(&mut source)?;
        source.keyboard.release_resource()?;
        let gone = ErrorReinjection::Reading(ErrorReadingInput::Platform(Errno::NODEV));
        assert_eq!(route.reinjector.move_ahead(), Err(gone));
        route.ends.check_closed()?;
        let closed = route.reinjector.move_ahead();
        assert_eq!(closed, Err(ErrorReinjection::ClosedItem));
        wait_removal(&source.path)
    }
}

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}
#[cfg(not(all(target_os = "linux", target_pointer_width = "64")))]
fn main() {}
