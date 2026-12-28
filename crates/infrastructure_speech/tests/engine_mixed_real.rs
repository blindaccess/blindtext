//! Order, failures and cutoff with eSpeak and the real Piper models. It only runs when it is asked
//! for: `cargo test -p infrastructure_speech --features models_by_hand --test engine_mixed_real`.

#[cfg(target_os = "linux")]
mod mixed_support;

#[cfg(target_os = "linux")]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod linux {
    use std::thread;
    use std::time::{Duration, Instant};

    use ffi_espeak::PreparationEspeak;
    use infrastructure_speech::engine_reader::{begin_reading, combine_engines, hours_speech};
    use infrastructure_speech::{ConfigurationEspeak, EngineReader, Espeak, Piper};

    use super::mixed_support::{
        READING, choose_models, drain_contents, enqueue_fast, models, register_entry,
    };

    // The longest text that the reader sends, cut after its first sound.
    fn verify_cutoff(engine: &mut EngineReader) {
        begin_reading(engine, &[READING; 60].join(" ")).unwrap();
        let cut_operation = engine.last_order();
        enqueue_fast(engine);
        let before = drain_contents(engine, true);
        assert_eq!(before.beginnings, [cut_operation]);
        let control = engine.control();
        thread::spawn(move || control.cut_off().unwrap())
            .join()
            .unwrap();
        enqueue_fast(engine);
        let later = engine.last_order();
        let after = drain_contents(engine, false);
        assert_eq!(after.beginnings, [later]);
        assert_eq!(after.failures, [] as [u64; 0]);
        assert!(after.pcm[&later].iter().any(|bits| bits & 0x7fff_ffff != 0));
        assert!(
            hours_speech(engine)
                .iter()
                .any(|hour| hour.order == later && hour.first_pcm.is_some())
        );
        eprintln!(
            "corte de {cut_operation}: solo inició {later} con {} muestras de eSpeak",
            after.pcm[&later].len()
        );
    }

    // Models that are not there are a failure, and not a reason to skip.
    #[test]
    fn absent_models_are_a_failure() {
        let house = std::path::Path::new("/nonexistent");
        let absent = || Some(house.join("absent"));
        for (library, voice) in [(None, None), (absent(), None), (None, absent())] {
            let chosen =
                std::panic::catch_unwind(|| choose_models(house, library, voice).is_some());
            assert!(chosen.is_err());
        }
    }

    #[test]
    fn order_and_cutoff_are_shared_by_both_engines() {
        let models = models().expect("the models of Daniela");
        let preparation = PreparationEspeak::new_instance().unwrap();
        let espeak = Espeak::make(preparation, ConfigurationEspeak::default()).unwrap();
        let piper = Piper::create_for_ipa(models).unwrap();
        let mut engine = combine_engines(espeak, piper, None);
        assert!(matches!(engine, EngineReader::Mixed(_)));
        engine.register_consumer(thread::current()).unwrap();

        enqueue_fast(&mut engine);
        begin_reading(&mut engine, READING).unwrap();
        begin_reading(&mut engine, "").unwrap();
        begin_reading(&mut engine, "Segunda línea de la lectura.").unwrap();
        let mut registration = drain_contents(&mut engine, true);
        enqueue_fast(&mut engine);
        register_entry(
            &mut engine,
            &mut registration,
            Instant::now() + Duration::from_secs(25),
            false,
        );
        assert_eq!(registration.beginnings, [1, 2, 4, 5]);
        assert_eq!(registration.failures, [3]);
        let fast_items: Vec<_> = hours_speech(&engine)
            .iter()
            .filter(|hour| hour.first_pcm.is_some())
            .map(|hour| hour.order)
            .collect();
        assert_eq!(fast_items, [1, 5]);
        assert!(
            registration
                .pcm
                .values()
                .all(|pcm| pcm.iter().any(|bits| bits & 0x7fff_ffff != 0))
        );
        verify_cutoff(&mut engine);
        eprintln!(
            "inicios {:?}, fallo {:?}, eSpeak {} muestras, Daniela {} muestras",
            registration.beginnings,
            registration.failures,
            registration.pcm[&1].len(),
            registration.pcm[&2].len()
        );
    }
}
