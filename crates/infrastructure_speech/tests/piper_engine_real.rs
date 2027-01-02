//! Native test of the Daniela engine: full phrase without gaps and a cut in the middle of the
//! phrase.
//!
//! Needs ONNX Runtime 1.31.1 and the Daniela High voice installed. The paths come from
//! `BLINDTEXT_ORT` (the .so library) and `BLINDTEXT_VOZ` (the voice folder); without those
//! variables the test VM's paths are used. It only runs when it is asked for, and fails without
//! them: `cargo test -p infrastructure_speech --features models_by_hand --test piper_engine_real`.
//! The environment itself turns off ONNX Runtime telemetry when created, so no variable is needed.
#![forbid(unsafe_code)]

#[cfg(target_os = "linux")]
#[allow(clippy::expect_used)]
mod linux {
    use std::path::PathBuf;
    use std::time::Duration;

    use application_layer::SpeechEngine;
    use infrastructure_speech::piper_engine::{ModelsDaniela, PartsModel, Piper};

    /// Daniela's frequency, for measuring durations.
    const FREQUENCY: usize = 22_050;
    /// The longest silence allowed inside the phrase, in samples (300 ms).
    const GAP_MAXIMUM: usize = FREQUENCY * 3 / 10;
    /// Longest wait for the audio of a phrase, and for what is left of it after a cut.
    const PHRASE_WAIT: Duration = Duration::from_secs(120);
    const CUT_CHECKS: u32 = 60;
    /// What is synthesized: two sentences with a comma.
    const PHRASE: &str =
        "La ventana está abierta, el correo llegó esta mañana. Los documentos están listos.";

    fn models() -> ModelsDaniela {
        let library = std::env::var_os("BLINDTEXT_ORT").map_or_else(
            || {
                PathBuf::from(format!(
                    "{}/ort-1.31.1/libonnxruntime.so.1.31.1",
                    home_directory()
                ))
            },
            PathBuf::from,
        );
        let voice = std::env::var_os("BLINDTEXT_VOZ").map_or_else(
            || {
                PathBuf::from(format!(
                    "{}/.local/share/blindtext/voces/es_AR-daniela-high",
                    home_directory()
                ))
            },
            PathBuf::from,
        );
        assert!(
            library.exists() && voice.join("transmision").exists(),
            "faltan {} o {}",
            library.display(),
            voice.display()
        );
        ModelsDaniela {
            library,
            json: voice.join("es_AR-daniela-high.onnx.json").into(),
            parts: PartsModel::Split {
                encoder: voice.join("transmision/es_AR-daniela-high.encoder.onnx"),
                decoder: voice.join("transmision/es_AR-daniela-high.decoder.onnx"),
            },
            threads: 2,
            tone: domain::DanielaPitch::default(),
            speed: domain::DanielaSpeed::default(),
            duration: domain::DanielaDuration::default(),
            accelerator: None,
        }
    }

    fn home_directory() -> String {
        std::env::var("HOME").unwrap_or_else(|_| "/home/blindtext".to_owned())
    }

    /// Why the reading of a phrase ended.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum End {
        Completed,
        Limit,
        Late,
        Failed,
    }

    /// Drains the engine until the phrase ends or the deadline runs out; returns the PCM.
    fn drain_contents(engine: &mut Piper, limit: usize, wait: Duration) -> (Vec<f32>, End) {
        let mut pcm = Vec::new();
        let mut block_segment = [0.0_f32; 4096];
        let upper_bound = std::time::Instant::now() + wait;
        while pcm.len() < limit {
            if std::time::Instant::now() >= upper_bound {
                return (pcm, End::Late);
            }
            match engine.synthesize(&mut block_segment) {
                Ok(audio_chunk) => {
                    pcm.extend_from_slice(&block_segment[..audio_chunk.samples]);
                    if audio_chunk.completed_record && audio_chunk.samples == 0 && !pcm.is_empty() {
                        return (pcm, End::Completed);
                    }
                    if audio_chunk.samples == 0 {
                        std::thread::sleep(std::time::Duration::from_millis(2));
                    }
                }
                Err(_) => return (pcm, End::Failed),
            }
        }
        (pcm, End::Limit)
    }

    /// The longest silence in the PCM, in samples, with a -50 dBFS threshold over 5 ms windows.
    #[allow(clippy::cast_precision_loss)] // the window is small: 110 samples
    fn gap_more_long(pcm: &[f32]) -> usize {
        let pane = FREQUENCY / 200;
        let threshold = 10.0_f32.powf(-50.0 / 20.0);
        let mut greater = 0;
        let mut gap = 0;
        for audio_chunk in pcm.chunks(pane) {
            let energy =
                audio_chunk.iter().map(|m| m * m).sum::<f32>() / audio_chunk.len().max(1) as f32;
            if energy.sqrt() < threshold {
                gap += audio_chunk.len();
            } else {
                greater = greater.max(gap);
                gap = 0;
            }
        }
        greater.max(gap)
    }

    fn engine() -> Piper {
        let models = models();
        let preparation =
            ffi_espeak::PreparationEspeak::new_with_chunk(60).expect("no se pudo preparar eSpeak");
        Piper::make(preparation, models).expect("no se pudo crear el motor")
    }

    // eSpeak starts once per process, so one test makes every check in order.
    #[test]
    fn speaks_whole_phrases_and_stops_at_once() {
        let mut engine = engine();
        assert_eq!(engine.frequency(), 22_050);
        a_phrase_is_complete_and_has_no_gaps(&mut engine);
        a_cut_stops_the_audio(&mut engine);
        a_long_text_starts_and_stops_like_a_short_one(&mut engine);
    }

    fn a_phrase_is_complete_and_has_no_gaps(engine: &mut Piper) {
        engine
            .launch(PHRASE, domain::Priority::Enqueue)
            .expect("iniciar");
        let (pcm, end) = drain_contents(engine, FREQUENCY * 12, PHRASE_WAIT);
        assert_eq!(end, End::Completed, "la frase no llegó a su final");
        assert!(
            pcm.len() > FREQUENCY,
            "la frase sonó {} muestras",
            pcm.len()
        );
        let gap = gap_more_long(&pcm);
        assert!(gap <= GAP_MAXIMUM, "hueco de {gap} muestras en la frase");
    }

    fn a_cut_stops_the_audio(engine: &mut Piper) {
        let long_form = [PHRASE; 6].join(" ");
        engine
            .launch(&long_form, domain::Priority::Enqueue)
            .expect("iniciar");
        let (_, end) = drain_contents(engine, FREQUENCY / 2, PHRASE_WAIT);
        assert_eq!(end, End::Limit, "no hubo audio antes del corte");
        engine.cancel().expect("cancelar");
        // Nothing of the phrase that was cut comes later.
        let mut block = [0.0_f32; 4096];
        for _ in 0..CUT_CHECKS {
            let chunk = engine
                .synthesize(&mut block)
                .expect("el motor falló después del corte");
            assert_eq!(chunk.samples, 0, "sonó algo después del corte");
            std::thread::sleep(Duration::from_millis(5));
        }
        // And the engine is still there for the next one.
        engine
            .launch(PHRASE, domain::Priority::Enqueue)
            .expect("iniciar después del corte");
        let (_, end) = drain_contents(engine, FREQUENCY * 12, PHRASE_WAIT);
        assert_eq!(end, End::Completed, "el motor no siguió después del corte");
    }

    // The model works on one sentence at a time, and a cut does not wait for it.
    fn a_long_text_starts_and_stops_like_a_short_one(engine: &mut Piper) {
        let [mut short, mut long, mut after_cut] = [const { Vec::new() }; 3];
        // each round has words of its own, so that no answer comes from what is remembered
        for name in ["Ana", "Bruno", "Carla", "Dardo", "Elena"] {
            // nothing sounds before the short one, so its time has no cut in it
            short.push(first_sound(engine, &format!("{name} llegó temprano.")));
            finish(engine);
            let text = format!("{name} cerró la ventana. {}", [PHRASE; 40].join(" "));
            long.push(first_sound(engine, &text));
            after_cut.push(first_sound(engine, &format!("{name} salió tarde.")));
            finish(engine);
        }
        let [short, long, after_cut] = [short, long, after_cut].map(median);
        assert!(is_as_quick(long, short), "{short:?} y {long:?}");
        assert!(is_as_quick(after_cut, short), "{short:?} y {after_cut:?}");
    }

    // Let the phrase sound to its end.
    fn finish(engine: &mut Piper) {
        let (_, end) = drain_contents(engine, FREQUENCY * 12, PHRASE_WAIT);
        assert_eq!(end, End::Completed, "la frase no llegó a su final");
    }

    // Tell whether an answer takes about the same as one of an engine that had nothing to do.
    fn is_as_quick(time: Duration, free: Duration) -> bool {
        time < free * 4
    }

    // The one in the middle, which a pause of the computer in one of them does not change.
    fn median(mut times: Vec<Duration>) -> Duration {
        times.sort_unstable();
        times[times.len() / 2]
    }

    #[test]
    fn a_single_pause_does_not_change_the_median() {
        let usual = Duration::from_millis(20);
        for place in 0..5 {
            let mut times = vec![usual; 5];
            times[place] += Duration::from_millis(300);
            assert_eq!(median(times), usual);
        }
        // a second in every cut is not a pause, and the free engine does not have it
        let cut = median(vec![usual + Duration::from_secs(1); 5]);
        assert!(!is_as_quick(cut, usual) && is_as_quick(usual * 2, usual));
    }

    // Time from an urgent order to its first sample.
    fn first_sound(engine: &mut Piper, text: &str) -> Duration {
        let start = std::time::Instant::now();
        engine
            .launch(text, domain::Priority::Interrupt)
            .expect("iniciar");
        let (_, end) = drain_contents(engine, 1, PHRASE_WAIT);
        assert_eq!(end, End::Limit, "no sonó: {text}");
        start.elapsed()
    }
}
