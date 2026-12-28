//! Real tests of Daniela on `OpenVINO` and of the return to the processor.
//!
//! They need the files of `piper_engine_real.rs` and the plugin named by `BLINDTEXT_OPENVINO`.
//! Without the variables they end without checking anything, because the gates do not carry the
//! voice. A variable that names something that is not there is a failure.
#![forbid(unsafe_code)]

#[cfg(target_os = "linux")]
#[allow(clippy::unwrap_used)]
mod linux {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::{Duration, Instant};

    use application_layer::SpeechEngine;
    use infrastructure_speech::{
        AcceleratorDaniela, ModelsDaniela, OpenVinoDevice, PartsModel, Piper,
    };

    const FREQUENCY: usize = 22_050;
    const PHRASE: &str = "La ventana está abierta, el correo llegó esta mañana.";

    static FALLBACKS: AtomicU32 = AtomicU32::new(0);

    // Read a file name from the environment. What it names has to be there.
    fn existing(variable: &str) -> Option<PathBuf> {
        let path = PathBuf::from(std::env::var_os(variable)?);
        assert!(path.exists(), "{variable} names nothing");
        Some(path)
    }

    fn models(runtime: &str, plugin: &Path, device: OpenVinoDevice) -> Option<ModelsDaniela> {
        let voice = existing("BLINDTEXT_VOZ")?;
        Some(ModelsDaniela {
            library: existing(runtime)?,
            json: voice.join("es_AR-daniela-high.onnx.json").into(),
            parts: PartsModel::Split {
                encoder: voice.join("transmision/es_AR-daniela-high.encoder.onnx"),
                decoder: voice.join("transmision/es_AR-daniela-high.decoder.onnx"),
            },
            threads: 2,
            tone: domain::DanielaPitch::default(),
            speed: domain::DanielaSpeed::default(),
            duration: domain::DanielaDuration::default(),
            accelerator: Some(AcceleratorDaniela {
                library: plugin.to_owned(),
                device,
                cache: std::env::var_os("BLINDTEXT_OPENVINO_CACHE").map(PathBuf::from),
                on_fallback: || {
                    FALLBACKS.fetch_add(1, Ordering::Relaxed);
                },
            }),
        })
    }

    /// What came of a phrase until now.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    struct Heard {
        samples: usize,
        first: Duration,
    }

    // Collect the blocks of a phrase until it ends. One that stops halfway is not a phrase.
    fn collect(limit: Duration, mut read: impl FnMut() -> (usize, bool)) -> Result<Heard, Heard> {
        let start = Instant::now();
        let mut heard = Heard::default();
        while start.elapsed() < limit {
            let (samples, is_complete) = read();
            if heard.samples == 0 && samples > 0 {
                heard.first = start.elapsed();
            }
            heard.samples += samples;
            if is_complete && samples == 0 && heard.samples > 0 {
                return Ok(heard);
            }
            if samples == 0 {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        Err(heard)
    }

    // Speak two phrases with the request and count how many times it left the device.
    fn check(runtime: &str, plugin: &Path, device: OpenVinoDevice, fallbacks: u32) {
        let Some(models) = models(runtime, plugin, device) else {
            return;
        };
        if !is_alone() {
            return;
        }
        let preparation = ffi_espeak::PreparationEspeak::new_with_chunk(60).unwrap();
        let start = Instant::now();
        let mut engine = Piper::make(preparation, models).unwrap();
        let ready = start.elapsed();
        let mut block = [0.0_f32; 4096];
        for phrase in 1..=2 {
            engine.launch(PHRASE, domain::Priority::Enqueue).unwrap();
            let heard = collect(Duration::from_secs(60), || {
                let chunk = engine.synthesize(&mut block).unwrap();
                (chunk.samples, chunk.completed_record)
            })
            .unwrap();
            println!(
                "{device:?} ready={} ms phrase={phrase} first={} ms samples={}",
                ready.as_millis(),
                heard.first.as_millis(),
                heard.samples
            );
            assert!(heard.samples > FREQUENCY, "{heard:?}");
        }
        assert_eq!(FALLBACKS.load(Ordering::Relaxed), fallbacks);
    }

    // eSpeak starts once per process, so the running test repeats itself in a process of its own.
    fn is_alone() -> bool {
        const ALONE: &str = "BLINDTEXT_OPENVINO_ALONE";
        if std::env::var_os(ALONE).is_some() {
            return true;
        }
        let name = std::thread::current().name().unwrap().to_owned();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &name, "--nocapture", "--test-threads=1"])
            .env(ALONE, "1")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        println!("{text}{}", String::from_utf8_lossy(&output.stderr));
        assert!(
            output.status.success() && text.contains("phrase=2"),
            "{name}"
        );
        false
    }

    // A long beginning that never ends is a failure, and so is silence.
    #[test]
    fn a_phrase_that_stops_halfway_is_refused() {
        let limit = Duration::from_millis(30);
        let read = |blocks: &'static [(usize, bool)], rest| {
            let mut blocks = blocks.iter();
            collect(limit, move || blocks.next().copied().unwrap_or(rest))
        };
        assert_eq!(
            read(&[(40_000, false)], (0, false)).unwrap_err().samples,
            40_000
        );
        assert_eq!(read(&[], (0, true)), Err(Heard::default()));
        assert_eq!(
            read(&[(40_000, false), (5, false)], (0, true))
                .unwrap()
                .samples,
            40_005
        );
    }

    #[test]
    fn processor_plugin_speaks_without_leaving_the_device() {
        if let Some(plugin) = existing("BLINDTEXT_OPENVINO") {
            check("BLINDTEXT_ORT", &plugin, OpenVinoDevice::Cpu, 0);
        }
    }

    // Only a computer with an Intel graphics card and its driver can set `BLINDTEXT_OPENVINO_GPU`.
    #[test]
    fn graphics_card_speaks_without_leaving_the_device() {
        if std::env::var_os("BLINDTEXT_OPENVINO_GPU").is_some()
            && let Some(plugin) = existing("BLINDTEXT_OPENVINO")
        {
            check("BLINDTEXT_ORT", &plugin, OpenVinoDevice::Gpu, 0);
        }
    }

    #[test]
    fn missing_plugin_returns_to_the_processor() {
        check(
            "BLINDTEXT_ORT",
            Path::new("/nonexistent/plugin.so"),
            OpenVinoDevice::Cpu,
            1,
        );
    }

    #[test]
    fn absent_neural_processor_returns_to_the_processor() {
        // `BLINDTEXT_OPENVINO_NPU` says that this computer speaks with its own, without going back
        let has_one = std::env::var_os("BLINDTEXT_OPENVINO_NPU").is_some();
        if let Some(plugin) = existing("BLINDTEXT_OPENVINO") {
            check(
                "BLINDTEXT_ORT",
                &plugin,
                OpenVinoDevice::Npu,
                u32::from(!has_one),
            );
        }
    }

    // `BLINDTEXT_ORT_FAULTY` is the library of `faulty-runtime.c`, which fails one inference.
    #[test]
    fn failed_inference_repeats_the_phrase_on_the_processor() {
        if let Some(plugin) = existing("BLINDTEXT_OPENVINO") {
            check("BLINDTEXT_ORT_FAULTY", &plugin, OpenVinoDevice::Cpu, 1);
        }
    }
}
