//! First PCM from the eSpeak worker, for repetitions of text, letter and key.

#[cfg(not(target_os = "linux"))]
fn main() -> std::process::ExitCode {
    eprintln!("this benchmark needs Linux");
    std::process::ExitCode::from(2)
}

#[cfg(target_os = "linux")]
mod linux {
    use std::error::Error;
    use std::io;
    use std::time::{Duration, Instant};

    use application_layer::SpeechEngine;
    use domain::{Priority, SpellingMode};
    use ffi_espeak::PreparationEspeak;
    use infrastructure_speech::{
        ConfigurationEspeak, Espeak, SettingEspeak, hits_cache_espeak, hours_speech, start_spelling,
    };

    type Input = fn(&mut Espeak, &str) -> Result<(), Box<dyn Error>>;

    fn spoken_text(engine: &mut Espeak, spoken_text: &str) -> Result<(), Box<dyn Error>> {
        engine.launch(spoken_text, Priority::Enqueue)?;
        Ok(())
    }

    fn letter(engine: &mut Espeak, spoken_text: &str) -> Result<(), Box<dyn Error>> {
        start_spelling(
            engine,
            spoken_text,
            Priority::Enqueue,
            SpellingMode::Ordinary,
        )?;
        Ok(())
    }

    fn key_button(engine: &mut Espeak, spoken_text: &str) -> Result<(), Box<dyn Error>> {
        engine.start_key(spoken_text, Priority::Enqueue)?;
        Ok(())
    }

    fn consume(engine: &mut Espeak) -> Result<(), Box<dyn Error>> {
        let upper_bound = Instant::now() + Duration::from_secs(5);
        let mut pcm = [0.0; 1024];
        while Instant::now() < upper_bound {
            let audio_chunk = engine.synthesize(&mut pcm)?;
            if audio_chunk.completed_record {
                return Ok(());
            }
            if audio_chunk.samples == 0 {
                std::thread::sleep(Duration::from_micros(100));
            }
        }
        Err(io::Error::other("la orden no terminó").into())
    }

    fn measure(
        engine: &mut Espeak,
        input_entry: Input,
        spoken_text: &str,
    ) -> Result<(u64, u128), Box<dyn Error>> {
        let hits = hits_cache_espeak(engine);
        input_entry(engine, spoken_text)?;
        let id = engine.last_order();
        consume(engine)?;
        let time_elapsed = hours_speech(engine)
            .into_iter()
            .find(|hour| hour.order == id)
            .and_then(|hour| hour.first_pcm.zip(hour.taken))
            .ok_or_else(|| io::Error::other("faltó la hora del primer PCM"))?;
        Ok((
            hits_cache_espeak(engine) - hits,
            (time_elapsed.0 - time_elapsed.1).as_nanos(),
        ))
    }

    pub(super) fn execute() -> Result<(), Box<dyn Error>> {
        let configuration = ConfigurationEspeak::default();
        let mut engine = Espeak::make(PreparationEspeak::new_instance()?, configuration)?;
        let call_arguments: Vec<_> = std::env::args().skip(1).collect();
        let [requested_item, sequence_set] = call_arguments.as_slice() else {
            return Err(io::Error::other("se necesita un caso y un número de serie").into());
        };
        let sequence_set = sequence_set.parse::<u16>()?;
        let cases: [(&str, &str, Input); 5] = [
            ("rol", "botón", spoken_text),
            ("estado", "marcado", spoken_text),
            ("numero", "siete", spoken_text),
            ("letra", "a", letter),
            ("tecla", "Return", key_button),
        ];
        let (use_case, lexical_item, input_entry) = cases
            .into_iter()
            .find(|(use_case, _, _)| *use_case == requested_item)
            .ok_or_else(|| io::Error::other("caso desconocido"))?;
        let speed = SettingEspeak::speed(175)?;
        println!("caso,serie,ronda,tipo,aciertos,primer_pcm_ns");
        for processing_round in 0..38 {
            // The consecutive adjustment keeps the speed and forces a cache miss.
            engine.adjust(speed)?;
            measure_pair(
                &mut engine,
                use_case,
                input_entry,
                lexical_item,
                (sequence_set, processing_round),
            )?;
        }
        Ok(())
    }

    fn measure_pair(
        engine: &mut Espeak,
        use_case: &str,
        input_entry: Input,
        lexical_item: &str,
        (sequence_set, processing_round): (u16, u16),
    ) -> Result<(), Box<dyn Error>> {
        for (value_type, anticipated) in [("frio", 0), ("repetido", 1)] {
            let (hits, nanos) = measure(engine, input_entry, lexical_item)?;
            assert_eq!(hits, anticipated, "{use_case} {value_type}");
            if processing_round >= 8 {
                println!(
                    "{use_case},{sequence_set},{processing_round},{value_type},{hits},{nanos}"
                );
            }
        }
        Ok(())
    }
}

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}
