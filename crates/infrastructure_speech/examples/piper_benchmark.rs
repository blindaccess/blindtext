//! Measures neural work with Daniela High and ONNX Runtime, from phonemes to PCM.
//!
//! Run with ONNX Runtime 1.31.1 and the absolute path of its library.
//!
//! ```sh
//! ORT_DISABLE_TELEMETRY=1 cargo run --locked --release -p infraestructura_voz \
//!     --example banco_piper -- /ruta/libonnxruntime voz.onnx.json encoder.onnx decoder.onnx 2
//! ```
//!
//! ONNX and ORT graphs are supported. For ORT, use files with the `.ort` extension.
//!
//! The first time is taken when the PCM is received, and the total when the stream is exhausted.
//! The first audio has voice, because the reader does not play the silence before it. `hueco_ns` is
//! the time that a listener would spend without audio inside the phrase. Repetitions range from 1
//! to 100. The bench discards an initial pass per phrase profile.
//!
//! `--perfil hilos,techo,margen,duracion` goes after the repetitions. The default is the reader's
//! profile, `2,128,13,100`: from 1 to 32 threads, the longest segment from 1 to 256 frames, a
//! margin from 0 to 256 frames at each border, and the percentage of its own duration that the
//! audio keeps, from 55 to 150. After the profile, `--sin-espera-activa` disables the active
//! waiting of the global pool for the whole run. Finally, `--reposo-segundos N` adds between 1 and
//! 60 seconds of rest before each observation, after the warm-up. It adds `reposo_ns` to the CSV,
//! with the observed wait time. Inference times start when the wait ends. Finally, `--openvino
//! cpu|gpu|npu RUTA` measures on a device of the `OpenVINO` plugin. After the rest,
//! `--latido-segundos M` synthesizes a short phrase every M seconds of the wait. The CSV uses
//! nanoseconds and counts Unicode scalars in the `fonemas` column. The real-time factor is computed
//! as `total_ns * frecuencia_hz / (muestras * 1e9)`.

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "piper_benchmark/accelerator.rs"]
mod accelerator;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "piper_benchmark/idle.rs"]
mod idle;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "piper_benchmark/measurement.rs"]
mod measurement;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "piper_benchmark/execution.rs"]
mod execution;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "support/piper_model.rs"]
mod model;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "support/regular_file.rs"]
mod regular_file;

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn main() -> std::process::ExitCode {
    if let Err(error) = execution::execute() {
        eprintln!("Error del banco Piper. {error}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn main() {
    std::process::exit(2);
}
