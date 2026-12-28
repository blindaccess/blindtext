//! Regression with real ONNX Runtime 1.31.1 and the graph from `abi/generar_bucle.py`.

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod probe {
    use std::num::NonZeroU8;
    use std::path::Path;
    use std::sync::Barrier;
    use std::thread;
    use std::time::Duration;

    use ffi_onnxruntime::{
        DataTensorOnnx, ErrorOnnx, ExecutionOnnx, RuntimeOnnx, SessionOnnx, ThreadsSession,
    };

    /// Cuts that are tried before saying that none came in time.
    const ATTEMPTS: u8 = 20;

    fn run_loop(
        session: &SessionOnnx<'_>,
        order: &mut ExecutionOnnx<'_>,
        rounds: i64,
    ) -> Result<f32, ErrorOnnx> {
        let mut rounds = [rounds];
        let mut starting = [5.0];
        let quantity = session.tensor(&[], DataTensorOnnx::Integers(&mut rounds))?;
        let input_value = session.tensor(&[], DataTensorOnnx::Real(&mut starting))?;
        let output_result = order.execute(
            [(c"vueltas", quantity), (c"inicial", input_value)],
            c"salida",
        )?;
        Ok(output_result.view_f32()?.project_data[0])
    }

    fn verify_cutoff(outcome: Result<f32, ErrorOnnx>) -> String {
        let Err(ErrorOnnx::Operation {
            operation: "Run",
            detail,
            ..
        }) = outcome
        else {
            panic!("se esperaba el error nativo de Run, se obtuvo {outcome:?}");
        };
        assert!(detail.contains("terminate flag"), "{detail}");
        detail
    }

    // Cut while the operator runs. Another program may take the processor from either thread, and then
    // the cut comes before or after it: that attempt measures nothing, so there is another one.
    fn cut_in_progress(session: &SessionOnnx<'_>) -> Result<(), ErrorOnnx> {
        for attempt in 1..=ATTEMPTS {
            if let Err(ErrorOnnx::Operation { detail, .. }) = cut_once(session)? {
                assert!(detail.contains("terminate flag"), "{detail}");
                // the executor adds the operator when it is already running
                if detail.contains("bucle_de_prueba") {
                    eprintln!("Corte en curso, intento {attempt}. {detail}");
                    return Ok(());
                }
            }
        }
        panic!("la medición falló: ningún corte llegó con el operador en curso");
    }

    // Run the loop with a cut a bit later, and give how the loop ended.
    fn cut_once(session: &SessionOnnx<'_>) -> Result<Result<f32, ErrorOnnx>, ErrorOnnx> {
        let (mut long_form, mut cutoff) = session.prepare_execution()?;
        let ready_items = Barrier::new(2);
        thread::scope(|scope_range| {
            let fiber = scope_range.spawn(|| {
                ready_items.wait();
                thread::sleep(Duration::from_millis(25));
                cutoff.cancel()
            });
            ready_items.wait();
            let outcome = run_loop(session, &mut long_form, 1_000_000);
            match fiber.join() {
                Ok(cutoff) => cutoff?,
                Err(crash) => std::panic::resume_unwind(crash),
            }
            Ok(outcome)
        })
    }

    pub(super) fn inspect_state() -> Result<(), Box<dyn std::error::Error>> {
        let [library, model] = std::env::args_os()
            .skip(1)
            .collect::<Vec<_>>()
            .try_into()
            .map_err(|_| "uso: check_cancellation /ruta/a/libonnxruntime bucle.onnx")?;
        let model = std::fs::read(model)?;
        let runtime = RuntimeOnnx::load_data(Path::new(&library))?;
        let environment = runtime.create_environment(NonZeroU8::MIN)?;
        let session = environment.create_session(&model, ThreadsSession::SharedItems)?;
        test_session(&session)?;
        Ok(())
    }

    fn test_session(session: &SessionOnnx<'_>) -> Result<(), ErrorOnnx> {
        let (mut first_entry, mut cutoff_old) = session.prepare_execution()?;
        assert_eq!(
            run_loop(session, &mut first_entry, 2)?.to_bits(),
            5.0_f32.to_bits()
        );
        assert_eq!(
            run_loop(session, &mut first_entry, 3)?.to_bits(),
            (-5.0_f32).to_bits()
        );
        cutoff_old.cancel()?;
        let prior_state = verify_cutoff(run_loop(session, &mut first_entry, 1));
        eprintln!("Corte previo. {prior_state}");
        assert!(!prior_state.contains("bucle_de_prueba"), "{prior_state}");

        assert_eq!(
            verify_cutoff(run_loop(session, &mut first_entry, 1)),
            prior_state
        );
        drop(first_entry);
        cut_in_progress(session)?;

        let (mut new_instance, command_new) = session.prepare_execution()?;
        cutoff_old.cancel()?;
        drop(command_new);
        assert_eq!(
            run_loop(session, &mut new_instance, 3)?.to_bits(),
            (-5.0_f32).to_bits()
        );
        Ok(())
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    probe::inspect_state()
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn main() {
    std::process::exit(2);
}
