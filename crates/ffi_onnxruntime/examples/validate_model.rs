//! Checks the real loading of a model with the global and dedicated pools.

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::path::Path;

    use ffi_onnxruntime::RuntimeOnnx;

    let [library, model] = std::env::args_os()
        .skip(1)
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| "uso: validate_model /ruta/a/libonnxruntime modelo.onnx")?;
    let model = std::fs::read(model)?;
    let runtime = RuntimeOnnx::load_data(Path::new(&library))?;
    check_sessions(&runtime, &model)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn check_sessions(
    runtime: &ffi_onnxruntime::RuntimeOnnx,
    model: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    use std::num::NonZeroU8;

    use ffi_onnxruntime::{ErrorOnnx, ThreadsSession};

    let environment = runtime.create_environment(NonZeroU8::MIN.saturating_add(1))?;
    assert!(matches!(
        runtime.create_environment(NonZeroU8::MIN),
        Err(ErrorOnnx::EnvironmentBusy)
    ));
    let invalidates =
        environment.create_session(b"no es un modelo ONNX", ThreadsSession::SharedItems);
    assert!(matches!(
        invalidates,
        Err(ErrorOnnx::Operation {
            operation: "CreateSessionFromArray",
            ..
        })
    ));
    let shared = environment.create_session(model, ThreadsSession::SharedItems)?;
    let dedicated = environment.create_session(model, ThreadsSession::Dedicated(NonZeroU8::MIN))?;
    let entries = shared.amount_entries()?;
    let outputs = shared.amount_outputs()?;
    assert!(entries > 0 && outputs > 0);
    assert_eq!(entries, dedicated.amount_entries()?);
    assert_eq!(outputs, dedicated.amount_outputs()?);
    println!("ONNX Runtime, entradas={entries} salidas={outputs}, ambos modos");
    drop(dedicated);
    drop(shared);
    drop(invalidates);
    drop(environment);
    let environment_reopened = runtime.create_environment(NonZeroU8::MIN)?;
    let session_reopened =
        environment_reopened.create_session(model, ThreadsSession::SharedItems)?;
    assert_eq!(outputs, session_reopened.amount_outputs()?);
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn main() {
    std::process::exit(2);
}
