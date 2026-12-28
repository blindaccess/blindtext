//! Navigation with its own neural voice, with the real Piper models.
//!
//! `BLINDTEXT_NAVIGATION_VOICE` names the folder of the voice. It only runs when it is asked for:
//! `cargo test -p infrastructure_speech --features voices_by_hand --test engine_mixed_navigation`.

#[cfg(target_os = "linux")]
mod mixed_support;

#[cfg(target_os = "linux")]
#[allow(clippy::unwrap_used)]
mod linux {
    use std::path::PathBuf;
    use std::thread;
    use std::time::{Duration, Instant};

    use application_layer::SpeechEngine;
    use domain::Priority;
    use ffi_espeak::PreparationEspeak;
    use infrastructure_speech::engine_reader::{begin_reading, combine_engines, hours_speech};
    use infrastructure_speech::{ConfigurationEspeak, EngineReader, Espeak, Piper};

    use super::mixed_support::{
        FAST, READING, Record, drain_contents, enqueue_fast, models, models_of, register_entry,
    };

    /// Six phrases of each kind, because the engine remembers the last four.
    const PHRASES: [(&str, [&str; 6]); 3] = [
        ("letter", ["a", "be", "ce", "de", "efe", "ge"]),
        (
            "name",
            [
                "botón Aceptar",
                "enlace Inicio",
                "Documentos carpeta",
                "botón Cancelar",
                "casilla Recordar",
                "menú Archivo",
            ],
        ),
        (
            "line",
            [
                "Hay que presentar el documento y un comprobante de domicilio.",
                "Las clases empiezan el primer lunes de enero en la sede central.",
                "La oficina atiende de lunes a viernes, de ocho a catorce horas.",
                "El trámite también se puede hacer por internet, sin sacar turno.",
                "Los menores necesitan la autorización de una persona adulta.",
                "Si tenés dudas, escribí a la mesa de entradas o llamá.",
            ],
        ),
    ];

    #[test]
    fn navigation_speaks_with_its_own_neural_voice() {
        let folder = std::env::var_os("BLINDTEXT_NAVIGATION_VOICE").map(PathBuf::from);
        let folder = folder.expect("BLINDTEXT_NAVIGATION_VOICE has to name a voice");
        let models = models().expect("the reading voice is missing");
        let name = folder.file_name().unwrap().to_str().unwrap();
        let navigation = models_of(models.library.clone(), &folder, name)
            .expect("the navigation voice is missing");
        let preparation = PreparationEspeak::new_instance().unwrap();
        let espeak = Espeak::make(preparation, ConfigurationEspeak::default()).unwrap();
        let mut engine = combine_engines(
            espeak,
            Piper::create_for_ipa(models).unwrap(),
            Some(Piper::create_for_ipa(navigation).unwrap()),
        );
        assert!(matches!(engine, EngineReader::Mixed(_)));
        engine.register_consumer(thread::current()).unwrap();

        // Both voices share one order, and eSpeak only gives phonemes.
        enqueue_fast(&mut engine);
        begin_reading(&mut engine, READING).unwrap();
        enqueue_fast(&mut engine);
        let registration = drain_contents(&mut engine, false);
        assert_eq!(registration.beginnings, [1, 2, 3]);
        assert_eq!(registration.failures, [] as [u64; 0]);
        assert!(
            hours_speech(&engine)
                .iter()
                .all(|hour| hour.first_pcm.is_none())
        );

        // An interruption leaves only the last navigation phrase.
        begin_reading(&mut engine, READING).unwrap();
        drain_contents(&mut engine, true);
        engine.launch(FAST, Priority::Interrupt).unwrap();
        let last = engine.last_order();
        assert_eq!(drain_contents(&mut engine, false).beginnings, [last]);
        measure_first_audio(&mut engine);
    }

    /// Whether an order gave its first block and nothing failed.
    fn is_heard(registration: &Record, order: u64) -> bool {
        registration.beginnings == [order]
            && registration.failures.is_empty()
            && registration
                .pcm
                .get(&order)
                .is_some_and(|pcm| !pcm.is_empty())
    }

    /// Whether what an order gave is more than silence.
    fn is_audible(registration: &Record, order: u64) -> bool {
        let sounds = |pcm: &Vec<u32>| pcm.iter().any(|bits| bits & 0x7fff_ffff != 0);
        is_heard(registration, order) && registration.pcm.get(&order).is_some_and(sounds)
    }

    // An order that failed, or that never gave a block, has no time to measure.
    #[test]
    fn an_order_without_audio_is_not_measured() {
        let record = |failures, pcm: &[(u64, Vec<u32>)]| Record {
            beginnings: vec![7],
            failures,
            pcm: pcm.iter().cloned().collect(),
        };
        let sound = [(7, vec![0, 1_f32.to_bits()])];
        assert!(is_audible(&record(vec![], &sound), 7));
        assert!(!is_heard(&record(vec![7], &sound), 7));
        assert!(!is_heard(&record(vec![], &sound), 8));
        assert!(!is_heard(&record(vec![], &[]), 7));
        assert!(!is_audible(&record(vec![], &[(7, vec![0, 0])]), 7));
    }

    /// Prints the time from the order to the first PCM of navigation phrases.
    fn measure_first_audio(engine: &mut EngineReader) {
        for (kind, phrases) in PHRASES {
            let mut times: Vec<_> = (0..102)
                .map(|step| {
                    let limit = Instant::now() + Duration::from_secs(25);
                    let mut registration = Record::default();
                    let start = Instant::now();
                    engine
                        .launch(phrases[step % phrases.len()], Priority::Interrupt)
                        .unwrap();
                    let order = engine.last_order();
                    register_entry(engine, &mut registration, limit, true);
                    let elapsed = start.elapsed();
                    assert!(is_heard(&registration, order), "{kind}: order {order}");
                    register_entry(engine, &mut registration, limit, false);
                    assert!(is_audible(&registration, order), "{kind}: order {order}");
                    elapsed
                })
                .collect();
            times.sort_unstable();
            eprintln!(
                "{kind}: p50 {:?}, p95 {:?}, p99 {:?}",
                times[50], times[96], times[100]
            );
        }
    }
}
