//! Real tests of Daniela on `OpenVINO` and of the return to the processor.
//!
//! They only run when asked for, with `--features models_by_hand`, and fail without the voice
//! named by `BLINDTEXT_VOZ`, the runtime of `BLINDTEXT_ORT`, the plugin of `BLINDTEXT_OPENVINO`
//! and, for the failed inference, `BLINDTEXT_ORT_FAULTY`. The graphics card is also `--ignored`.
#![forbid(unsafe_code)]

#[cfg(target_os = "linux")]
#[allow(clippy::unwrap_used)]
mod linux {
    use std::path::{Path, PathBuf};
    use std::process::{Command, ExitStatus};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::{Duration, Instant};

    use application_layer::SpeechEngine;
    use infrastructure_speech::{
        AcceleratorDaniela, ModelsDaniela, OpenVinoDevice, PartsModel, Piper,
    };

    const FREQUENCY: usize = 22_050;
    const PHRASE: &str = "La ventana está abierta, el correo llegó esta mañana.";

    /// The weakest sample that belongs to a voice.
    const AUDIBLE: f32 = 0.01;
    /// What a process of its own may take to load the voice and say both phrases.
    const ALONE_LIMIT: Duration = Duration::from_secs(240);

    static FALLBACKS: AtomicU32 = AtomicU32::new(0);

    // Read a file name from the environment. It has to be set and what it names has to be there.
    fn existing(variable: &str) -> PathBuf {
        let path = std::env::var_os(variable).map(PathBuf::from);
        let path = path.filter(|path| path.exists());
        assert!(path.is_some(), "{variable} has to name a file");
        path.unwrap_or_default()
    }

    fn models(runtime: &str, plugin: &Path, device: OpenVinoDevice) -> ModelsDaniela {
        let voice = existing("BLINDTEXT_VOZ");
        ModelsDaniela {
            library: existing(runtime),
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
        }
    }

    /// What came of a phrase until now.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    struct Heard {
        samples: usize,
        /// When the first sample that somebody hears came.
        first: Option<Duration>,
    }

    // Collect the blocks of a phrase until it ends. One that stops halfway or is only silence is not a
    // phrase.
    fn collect(
        limit: Duration,
        elapsed: impl Fn() -> Duration,
        mut read: impl FnMut(&mut [f32]) -> (usize, bool),
    ) -> Result<Heard, Heard> {
        let mut heard = Heard::default();
        let mut block = [0.0_f32; 4096];
        while elapsed() < limit {
            let (samples, is_complete) = read(&mut block);
            let sound = &block[..samples];
            if !sound.iter().all(|sample| sample.is_finite()) {
                return Err(heard);
            }
            if heard.first.is_none() && sound.iter().any(|sample| sample.abs() > AUDIBLE) {
                heard.first = Some(elapsed());
            }
            heard.samples += samples;
            if is_complete && samples == 0 && heard.samples > 0 {
                return heard.first.map(|_| heard).ok_or(heard);
            }
            if samples == 0 {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        Err(heard)
    }

    // Speak two phrases and count how many times it left the device, at the start and by the end.
    fn check(runtime: &str, plugin: &Path, device: OpenVinoDevice, fallbacks: [u32; 2]) {
        let models = models(runtime, plugin, device);
        if !is_alone() {
            return;
        }
        let preparation = ffi_espeak::PreparationEspeak::new_with_chunk(60).unwrap();
        let start = Instant::now();
        let mut engine = Piper::make(preparation, models).unwrap();
        let ready = start.elapsed();
        assert_eq!(FALLBACKS.load(Ordering::Relaxed), fallbacks[0], "at start");
        for phrase in 1..=2 {
            engine.launch(PHRASE, domain::Priority::Enqueue).unwrap();
            let asked = Instant::now();
            let heard = collect(
                Duration::from_secs(60),
                || asked.elapsed(),
                |block| {
                    let chunk = engine.synthesize(block).unwrap();
                    (chunk.samples, chunk.completed_record)
                },
            )
            .unwrap();
            println!(
                "{device:?} ready={} ms phrase={phrase} first={} ms samples={}",
                ready.as_millis(),
                heard.first.unwrap_or_default().as_millis(),
                heard.samples
            );
            assert!(heard.samples > FREQUENCY, "{heard:?}");
        }
        assert_eq!(FALLBACKS.load(Ordering::Relaxed), fallbacks[1], "at end");
    }

    // eSpeak starts once per process, so the running test repeats itself in a process of its own.
    fn is_alone() -> bool {
        const ALONE: &str = "BLINDTEXT_OPENVINO_ALONE";
        if std::env::var_os(ALONE).is_some() {
            return true;
        }
        let name = std::thread::current().name().unwrap().to_owned();
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", &name, "--include-ignored", "--nocapture"])
            .arg("--test-threads=1")
            .env(ALONE, "1");
        let (status, text) = run_within(&mut command, ALONE_LIMIT);
        println!("{text}");
        let is_right = status.is_some_and(|status| status.success());
        assert!(is_right && text.contains("phrase=2"), "{name}: {status:?}");
        false
    }

    // Run a program and give what it wrote. One that takes longer is ended, and has no status.
    fn run_within(command: &mut Command, limit: Duration) -> (Option<ExitStatus>, String) {
        // a file never fills up, as a pipe that nobody reads does
        let output = tempfile::NamedTempFile::new().unwrap();
        let both = || output.as_file().try_clone().unwrap();
        let mut child = command.stdout(both()).stderr(both()).spawn().unwrap();
        let start = Instant::now();
        let mut status = child.try_wait().unwrap();
        while status.is_none() && start.elapsed() < limit {
            std::thread::sleep(Duration::from_millis(20));
            status = child.try_wait().unwrap();
        }
        if status.is_none() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let bytes = std::fs::read(output.path()).unwrap();
        (status, String::from_utf8_lossy(&bytes).into_owned())
    }

    // A program that stops before its first phrase is ended, and what it said until then is not lost.
    #[test]
    fn a_stuck_process_is_not_waited_for() {
        let run = |script: &str, limit| {
            let mut command = Command::new("sh");
            run_within(command.args(["-c", script]), limit)
        };
        let start = Instant::now();
        let (status, text) = run("echo ready; exec sleep 60", Duration::from_millis(500));
        assert!(status.is_none() && text == "ready\n", "{status:?} {text}");
        assert!(start.elapsed() < Duration::from_secs(30));
        let (status, text) = run("echo phrase=2; echo end >&2", Duration::from_secs(30));
        assert!(status.unwrap().success() && text == "phrase=2\nend\n");
    }

    // A long beginning that never ends is a failure, and so is silence.
    #[test]
    fn a_phrase_that_stops_halfway_is_refused() {
        let limit = Duration::from_millis(30);
        // each block has its length and the value of all its samples
        let read = |blocks: &'static [(usize, f32)], is_complete| {
            let mut blocks = blocks.iter();
            // the time only goes on while nothing comes, whatever this thread waits
            let clock = std::cell::Cell::new(Duration::ZERO);
            collect(
                limit,
                || clock.get(),
                |room| {
                    let Some(&(samples, value)) = blocks.next() else {
                        clock.set(clock.get() + Duration::from_millis(1));
                        return (0, is_complete);
                    };
                    std::thread::sleep(Duration::from_millis(50));
                    room[..samples].fill(value);
                    (samples, false)
                },
            )
        };
        assert_eq!(read(&[(4_000, 0.1)], false).unwrap_err().samples, 4_000);
        assert_eq!(read(&[], true), Err(Heard::default()));
        // zeros and what is not a number are not a voice
        assert!(read(&[(4_000, 0.0), (4_000, 0.0)], true).is_err());
        assert!(read(&[(4_000, 0.1), (5, f32::NAN)], true).is_err());
        let heard = read(&[(4_000, 0.0), (5, 0.1)], true).unwrap();
        assert_eq!(heard.samples, 4_005);
        assert!(heard.first.is_some());
    }

    #[test]
    fn processor_plugin_speaks_without_leaving_the_device() {
        let plugin = existing("BLINDTEXT_OPENVINO");
        check("BLINDTEXT_ORT", &plugin, OpenVinoDevice::Cpu, [0, 0]);
    }

    #[test]
    #[ignore = "needs an Intel graphics card and its driver"]
    fn graphics_card_speaks_without_leaving_the_device() {
        let plugin = existing("BLINDTEXT_OPENVINO");
        check("BLINDTEXT_ORT", &plugin, OpenVinoDevice::Gpu, [0, 0]);
    }

    #[test]
    fn missing_plugin_returns_to_the_processor() {
        check(
            "BLINDTEXT_ORT",
            Path::new("/nonexistent/plugin.so"),
            OpenVinoDevice::Cpu,
            [1, 1],
        );
    }

    #[test]
    fn absent_neural_processor_returns_to_the_processor() {
        // `BLINDTEXT_OPENVINO_NPU` says that this computer speaks with its own, without going back
        let has_one = std::env::var_os("BLINDTEXT_OPENVINO_NPU").is_some();
        let plugin = existing("BLINDTEXT_OPENVINO");
        let back = u32::from(!has_one);
        check("BLINDTEXT_ORT", &plugin, OpenVinoDevice::Npu, [back, back]);
    }

    // `BLINDTEXT_ORT_FAULTY` is the library of `faulty-runtime.c`, which fails one inference.
    #[test]
    fn failed_inference_repeats_the_phrase_on_the_processor() {
        let plugin = existing("BLINDTEXT_OPENVINO");
        check("BLINDTEXT_ORT_FAULTY", &plugin, OpenVinoDevice::Cpu, [0, 1]);
    }
}
