//! Connects real espeak pcm to the native pipewire output stream.

#[cfg(target_os = "linux")]
#[path = "support/callback_measurement.rs"]
mod callback_measurement;

#[cfg(target_os = "linux")]
#[path = "support/native_output.rs"]
mod native_output;

#[cfg(target_os = "linux")]
#[path = "support/consumer_hold.rs"]
mod consumer_hold;

#[cfg(target_os = "linux")]
#[path = "voice_output/pending.rs"]
mod pending;

#[cfg(target_os = "linux")]
mod linux {
    use crate::callback_measurement::MeasurementCallback;
    use crate::consumer_hold::ConsumerHold;
    use crate::native_output::{
        Life, Outcome, Source, check_running, close_output, failure, link_gate, open_output,
        open_source, require, run_cycles, say, until, wait_last_given,
    };
    use crate::pending::{FailureWriting, PcmPending, SIZE_PCM, cut_and_clear};
    use application_layer::{ChunkSpeech, SpeechEngine};
    use domain::Priority;
    use ffi_espeak::PreparationEspeak;
    use ffi_linux::AllocatorCounter;
    use ffi_pipewire::{ConfigurationOutput, LibraryPipewire, ProcessAudio, StreamOutput};
    use infrastructure_audio::ProcessorAudio;
    use infrastructure_speech::{ConfigurationEspeak, ErrorEngineSpeech, Espeak};
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::thread::{self, ThreadId};
    use std::time::{Duration, Instant};

    const SAMPLES_FADE: usize = 96;
    const PHRASE: &str = "prueba de voz del lector de pantalla";
    const OLD_PHRASE: &str =
        "anuncio anterior largo para llenar las colas de voz y audio antes del corte";
    const PAUSE: Duration = Duration::from_millis(1);

    #[global_allocator]
    static ALLOCATOR: AllocatorCounter = AllocatorCounter;

    #[derive(Default)]
    struct Counters {
        samples: AtomicU64,
        copied_items: AtomicU64,
        dropped_items: AtomicU64,
        no_zero: AtomicU64,
        unacceptable: AtomicBool,
        life: Life,
        hold: ConsumerHold,
        /// What had been copied when the hold was confirmed.
        copied_paused: AtomicU64,
    }

    impl Counters {
        /// What sounded so far.
        fn played(&self) -> Played {
            Played {
                copied: self.copied_items.load(Ordering::Acquire),
                no_zero: self.no_zero.load(Ordering::Acquire),
            }
        }
    }

    /// Samples taken from the queue, and the ones of them that are not silence.
    #[derive(Clone, Copy, Default, PartialEq, Eq)]
    struct Played {
        copied: u64,
        no_zero: u64,
    }

    impl Played {
        const fn since(self, base: Self) -> Self {
            Self {
                copied: self.copied.saturating_sub(base.copied),
                no_zero: self.no_zero.saturating_sub(base.no_zero),
            }
        }
    }

    struct StateReading<'a> {
        counters: &'a Counters,
        alerts: u64,
        /// The last order that the engine could not say whole.
        failed: Option<u64>,
    }

    impl<'a> StateReading<'a> {
        const fn new(counters: &'a Counters) -> Self {
            Self {
                counters,
                alerts: 0,
                failed: None,
            }
        }

        // The samples of a whole phrase. One that failed counts as nothing, because the totals of its
        // beginning match too.
        fn whole(&self, engine: &Espeak, samples: u64) -> u64 {
            if self.failed == Some(engine.last_order()) {
                0
            } else {
                samples
            }
        }
    }

    struct ProcessorMeasured {
        processor: ProcessorAudio<64>,
        counters: Arc<Counters>,
        thread_control: ThreadId,
        cycle: u8,
        measurement: MeasurementCallback,
    }

    impl ProcessAudio for ProcessorMeasured {
        fn execute_processing(&mut self, output_result: &mut [f32]) {
            let mut _guard_measurement = self.measurement.guard_unwind();
            _guard_measurement = self
                .measurement
                .before_of_process(&self.counters.life.measurement, self.cycle == 1);
            let counters = &self.counters;
            if counters.hold.keeps_silent() {
                output_result.fill(0.0);
            } else {
                let summary = self.processor.execute_processing(output_result);
                let (copied, dropped) = (summary.copied_items, summary.dropped_items);
                counters
                    .copied_items
                    .fetch_add(copied as u64, Ordering::Relaxed);
                counters
                    .dropped_items
                    .fetch_add(dropped as u64, Ordering::Relaxed);
            }
            let is_valid = |sample: &f32| sample.is_finite() && sample.abs() <= 1.0;
            if !output_result.iter().all(is_valid) {
                counters.unacceptable.store(true, Ordering::Relaxed);
            }
            let no_zero = output_result.iter().filter(|sample| **sample != 0.0);
            counters
                .no_zero
                .fetch_add(no_zero.count() as u64, Ordering::Relaxed);
            counters
                .samples
                .fetch_add(output_result.len() as u64, Ordering::Relaxed);
            counters.life.note_callback();
        }
    }

    impl Drop for ProcessorMeasured {
        fn drop(&mut self) {
            self.counters.life.note_drop(self.thread_control);
        }
    }

    struct SummaryCutoff {
        pcm_pending: usize,
        audio_discarded: u64,
        old_accepted: u64,
        base: Played,
    }

    pub fn execute() -> Outcome {
        // espeak claims its global cycle before creating any other thread of the backend.
        let preparation = PreparationEspeak::new()?;
        let mut engine = Espeak::make(preparation, ConfigurationEspeak::default())?;
        require(engine.frequency() != 0, "voz.frecuencia_invalida")?;
        let test_cutoff =
            std::env::var("BLINDTEXT_PROBAR_CORTE_VOZ").is_ok_and(|value| value == "1");
        run_cycles(|library, cycle| check_cycle(library, &mut engine, cycle, test_cutoff))
    }

    fn check_cycle(
        library: LibraryPipewire,
        engine: &mut Espeak,
        cycle: u8,
        test_cutoff: bool,
    ) -> Outcome {
        let counters = Arc::new(Counters::default());
        let frequency = engine.frequency();
        let gate = link_gate(cycle)?;
        say(&format!("voz frecuencia {frequency} ciclo {cycle}"))?;
        let mut voice = Voice::open(library, engine, &counters, cycle)?;
        voice.wait_link(&gate)?;
        let cutoff = test_cutoff.then(|| voice.cut_old_phrase()).transpose()?;
        let base = cutoff.as_ref().map_or(Played::default(), |cut| cut.base);
        let [synthesized, accepted] = voice.say_phrase(base)?;
        let whole = voice.reading.whole(voice.engine, synthesized);
        let alerts = voice.reading.alerts;
        let closed = close_output(voice.stream, &counters.life)?;
        drop(voice.source);
        let played = counters.played().since(base);
        check_played(&counters, [whole, accepted], played)?;
        tell_cutoff(cycle, cutoff.as_ref());
        println!("avisos recuperables del motor ciclo {cycle}: {alerts}");
        println!(
            "voz nativa comprobada ciclo {cycle} frecuencia {frequency} sintetizadas {synthesized} aceptadas {accepted} copiadas {} no_cero {}",
            played.copied, played.no_zero
        );
        Ok(closed.finish(cycle, &counters.life, &counters.samples)?)
    }

    fn tell_cutoff(cycle: u8, cutoff: Option<&SummaryCutoff>) {
        if let Some(cutoff) = cutoff {
            println!(
                "corte voz comprobado ciclo {cycle} pcm_pendiente {} audio_descartado {} antiguas_copiadas {} antiguas_aceptadas {}",
                cutoff.pcm_pending, cutoff.audio_discarded, cutoff.base.copied, cutoff.old_accepted
            );
        }
    }

    /// The whole phrase was accepted and played, and some of it sounds.
    fn check_played(
        counters: &Counters,
        [synthesized, accepted]: [u64; 2],
        played: Played,
    ) -> Outcome {
        let strange = counters.unacceptable.load(Ordering::Acquire);
        require(!strange, "audio.muestras_invalidas")?;
        let is_whole = synthesized > 0 && accepted == synthesized && played.copied == accepted;
        let sounds = (1..=played.copied).contains(&played.no_zero);
        Ok(require(is_whole && sounds, "audio.voz_nativa_incompleta")?)
    }

    /// The engine, its output and what is on the way from one to the other.
    struct Voice<'a> {
        engine: &'a mut Espeak,
        source: Source<64>,
        stream: StreamOutput<ProcessorMeasured>,
        reading: StateReading<'a>,
        pending: PcmPending,
        pcm: [f32; SIZE_PCM],
        limit: Instant,
    }

    impl<'a> Voice<'a> {
        fn open(
            library: LibraryPipewire,
            engine: &'a mut Espeak,
            counters: &'a Arc<Counters>,
            cycle: u8,
        ) -> Outcome<Self> {
            let (source, processor) = open_source::<64>(128, &[])?;
            let receiver = ProcessorMeasured {
                processor: processor.with_fade_cutoff(SAMPLES_FADE)?,
                counters: Arc::clone(counters),
                thread_control: thread::current().id(),
                cycle,
                measurement: MeasurementCallback::default(),
            };
            let quantum = 128 * u32::from(cycle);
            let config = ConfigurationOutput::new(engine.frequency(), quantum, 4096)?;
            Ok(Self {
                engine,
                source,
                stream: open_output(library, config, receiver, cycle)?,
                reading: StateReading::new(counters),
                pending: PcmPending::new(),
                pcm: [0.0; SIZE_PCM],
                limit: Instant::now() + Duration::from_secs(8),
            })
        }

        /// Repeats an attempt while the stream runs and there is time.
        fn wait<T>(&self, mut attempt: impl FnMut() -> Outcome<Option<T>>) -> Outcome<T> {
            until(self.limit, PAUSE, "audio.plazo_voz_salida", || {
                check_running(&self.stream)?;
                attempt()
            })
        }

        fn wait_link(&self, gate: &Path) -> Outcome {
            self.wait(|| Ok(gate.is_file().then_some(())))
        }

        /// The next samples of the engine; none when it only tells something.
        fn read(&mut self) -> Outcome<ChunkSpeech> {
            let engine = &mut *self.engine;
            let chunk = read_chunk(&mut self.pcm, &mut self.reading, |destination| {
                engine.synthesize(destination)
            })?;
            require(chunk.samples <= SIZE_PCM, "voz.trozo_mayor_que_destino")?;
            Ok(chunk)
        }

        /// Moves one step: reads from the engine when nothing is pending, and otherwise gives it
        /// to the output. Returns how many samples it read and how many it gave.
        fn advance(&mut self) -> Outcome<[u64; 2]> {
            check_running(&self.stream)?;
            require(Instant::now() < self.limit, "audio.plazo_voz_salida")?;
            if self.pending.blank() {
                let chunk = self.read()?;
                self.pending
                    .load_data(&self.pcm, chunk)
                    .map_err(|()| failure("voz.protocolo_pcm_invalido"))?;
                return Ok([chunk.samples as u64, 0]);
            }
            match self.pending.author(&mut self.source.producer) {
                Ok(given) => Ok([0, given as u64]),
                Err(FailureWriting::Output(error)) => Err(error.into()),
                Err(FailureWriting::AcceptanceExceeded) => {
                    Err(failure("audio.aceptacion_fuera_de_rango").into())
                }
            }
        }

        /// Says the phrase until its last sample is played. Returns how many samples the engine
        /// made and how many the output took.
        fn say_phrase(&mut self, base: Played) -> Outcome<[u64; 2]> {
            self.engine.launch(PHRASE, Priority::Removal)?;
            let mut total = [0_u64; 2];
            while !self.pending.finished_job() {
                let step = self.advance()?;
                total = [total[0] + step[0], total[1] + step[1]];
                if step == [0, 0] {
                    thread::sleep(PAUSE);
                }
            }
            let counters = self.reading.counters;
            self.wait(|| {
                let played = counters.played().since(base);
                let is_played = total[1] > 0 && played.copied == total[1] && played.no_zero > 0;
                let is_measured = counters.life.callbacks() >= 4 && counters.life.is_measured();
                Ok((is_played && is_measured).then_some(()))
            })?;
            wait_last_given(&self.stream, |attempt| self.wait(attempt))?;
            Ok(total)
        }

        /// Cuts a phrase with samples in both queues. None of them may sound after it.
        fn cut_old_phrase(&mut self) -> Outcome<SummaryCutoff> {
            self.engine.launch(OLD_PHRASE, Priority::Removal)?;
            let old_accepted = self.fill_queues()?;
            let pcm_pending = self.cut_pending()?;
            let callbacks = self.reading.counters.life.callbacks();
            self.wait_end_of_cut_speech()?;
            let (base, audio_discarded) = self.wait_audio_discarded(callbacks)?;
            // the new generation begins without samples
            self.source.fill(&[])?;
            let is_whole = audio_discarded > 0
                && base.copied.checked_add(audio_discarded) == Some(old_accepted);
            require(is_whole, "audio.corte_pcm_incompleto")?;
            Ok(SummaryCutoff {
                pcm_pending,
                audio_discarded,
                old_accepted,
                base,
            })
        }

        /// Cuts the voice and the audio, and forgets what was on the way. Returns how much it was.
        fn cut_pending(&mut self) -> Outcome<usize> {
            let pcm_pending = self.pending.remaining().len();
            require(pcm_pending > 0, "voz.pendiente_viejo_ausente")?;
            let control = self.engine.control();
            let cleaned = cut_and_clear(&mut self.pending, &control, &self.source.control)
                .map_err(|_| failure("voz.corte_incompleto"))?;
            let is_clean = cleaned == pcm_pending && self.pending.blank();
            require(is_clean, "voz.pendiente_viejo_no_limpiado")?;
            Ok(pcm_pending)
        }

        /// Speaks until the output cannot take more behind a consumer that is held. Returns how
        /// many samples it took.
        fn fill_queues(&mut self) -> Outcome<u64> {
            let mut accepted = 0;
            let mut is_held = false;
            loop {
                let is_long = !self.pending.finished_job();
                require(is_long, "voz.frase_vieja_fue_corta")?;
                let step = self.advance()?;
                accepted += step[1];
                if step != [0, 0] {
                    continue;
                }
                let is_full = !self.pending.blank() && self.has_sounded();
                if is_full && is_held {
                    return Ok(accepted);
                }
                if is_full {
                    self.hold_consumer()?;
                    is_held = true;
                }
                thread::sleep(PAUSE);
            }
        }

        fn has_sounded(&self) -> bool {
            let counters = self.reading.counters;
            counters.life.callbacks() > 0 && counters.played().no_zero > 0
        }

        /// Stops the consumption and waits until a callback has seen the order.
        fn hold_consumer(&self) -> Outcome {
            let counters = self.reading.counters;
            let before = counters.hold.hold();
            self.wait(|| Ok(counters.hold.is_confirmed(before).then_some(())))?;
            let copied = counters.played().copied;
            counters.copied_paused.store(copied, Ordering::Release);
            Ok(())
        }

        /// The engine ends the phrase that was cut without giving more samples of it.
        fn wait_end_of_cut_speech(&mut self) -> Outcome {
            // the cut is done, so what was queued can be consumed
            self.reading.counters.hold.release();
            loop {
                check_running(&self.stream)?;
                require(Instant::now() < self.limit, "audio.plazo_voz_salida")?;
                let chunk = self.read()?;
                require(chunk.samples == 0, "voz.pcm_viejo_tras_corte")?;
                if chunk.completed_record {
                    return Ok(());
                }
                thread::sleep(PAUSE);
            }
        }

        /// What had been played and what was dropped, once two callbacks say the same.
        fn wait_audio_discarded(&self, callbacks_to_the_cutoff: u64) -> Outcome<(Played, u64)> {
            let counters = self.reading.counters;
            let mut previous = None;
            let mut last_callback = callbacks_to_the_cutoff;
            let done = self.wait(|| {
                let callbacks = counters.life.callbacks();
                let dropped = counters.dropped_items.load(Ordering::Acquire);
                if callbacks <= last_callback || dropped == 0 {
                    return Ok(None);
                }
                last_callback = callbacks;
                let current = Some((counters.played(), dropped));
                let is_steady = previous == current;
                previous = current;
                Ok(current.filter(|_| is_steady))
            })?;
            check_nothing_copied(counters, done.0.copied)?;
            Ok(done)
        }
    }

    // Old audio copied when the consumption resumes is not excused by dropping the rest.
    fn check_nothing_copied(counters: &Counters, copied: u64) -> Result<(), std::io::Error> {
        let is_same = copied == counters.copied_paused.load(Ordering::Acquire);
        require(is_same, "audio.pcm_viejo_copiado_tras_corte")
    }

    /// Consumes exactly one result from the engine; notices contain no PCM. The counter and the
    /// diagnostic are observed from the control thread.
    fn read_chunk<F>(
        destination: &mut [f32],
        current_status: &mut StateReading<'_>,
        synthesize: F,
    ) -> Result<ChunkSpeech, ErrorEngineSpeech>
    where
        F: FnOnce(&mut [f32]) -> Result<ChunkSpeech, ErrorEngineSpeech>,
    {
        match synthesize(destination) {
            Ok(audio_chunk) => Ok(audio_chunk),
            Err(
                error @ (ErrorEngineSpeech::AnnouncementDiscarded { .. }
                | ErrorEngineSpeech::AnnouncementFailed { .. }
                | ErrorEngineSpeech::FailureSetting { .. }),
            ) => {
                current_status.alerts = current_status.alerts.saturating_add(1);
                if let ErrorEngineSpeech::AnnouncementDiscarded { id }
                | ErrorEngineSpeech::AnnouncementFailed { id, .. } = &error
                {
                    current_status.failed = Some(*id);
                }
                eprintln!("aviso recuperable de voz: {error:?}");
                Ok(ChunkSpeech {
                    samples: 0,
                    completed_record: false,
                })
            }
            Err(error) => Err(error),
        }
    }

    #[cfg(test)]
    mod test_suite {
        use super::*;
        use crate::native_output::{Given, check_cause, close_checked};
        use ffi_espeak::ErrorEspeak;
        use ffi_pipewire::FailureOutput;

        const SILENT: ChunkSpeech = ChunkSpeech {
            samples: 0,
            completed_record: false,
        };

        fn failed_state(operation: &'static str, current_status: i32) -> ErrorEspeak {
            ErrorEspeak::State {
                operation,
                current_status,
            }
        }

        #[test]
        fn recoverable_notices_do_not_suppress_next_pcm() {
            let counters = Counters::default();
            let mut state = StateReading::new(&counters);
            let faults = [
                ErrorEngineSpeech::AnnouncementDiscarded { id: 3 },
                ErrorEngineSpeech::AnnouncementFailed {
                    id: 4,
                    source_object: failed_state("sintetizar", -1),
                },
                ErrorEngineSpeech::FailureSetting {
                    submission: 5,
                    source_object: failed_state("tono", 22),
                },
            ];
            let mut destination = [7.0_f32; 4];
            for error in faults {
                let chunk = read_chunk(&mut destination, &mut state, move |_| Err(error)).unwrap();
                assert_eq!(chunk, SILENT);
                assert_eq!(destination, [7.0; 4]);
            }
            assert_eq!(state.alerts, 3);

            let whole = ChunkSpeech {
                samples: 2,
                completed_record: true,
            };
            let chunk = read_chunk(&mut destination, &mut state, |destination| {
                destination[..2].copy_from_slice(&[0.25, -0.5]);
                Ok(whole)
            });
            assert_eq!(chunk.unwrap(), whole);
            assert_eq!(&destination[..2], &[0.25, -0.5]);
            assert_eq!(state.alerts, 3);
        }

        #[test]
        fn an_engine_that_is_gone_is_a_failure() {
            let counters = Counters::default();
            let mut state = StateReading::new(&counters);
            let gone = read_chunk(&mut [0.0; 4], &mut state, |_| {
                Err(ErrorEngineSpeech::Disconnected)
            });
            assert!(matches!(gone, Err(ErrorEngineSpeech::Disconnected)));
        }

        // The samples of a buffer that was not given are copied too, so they say nothing of it.
        #[test]
        fn a_last_buffer_that_is_not_given_is_a_failure() {
            assert!(check_cause(None).is_ok());
            let error = check_cause(Some(FailureOutput::Protocol)).unwrap_err();
            assert!(error.to_string().contains("audio.entrega_fallida"));
        }

        // Everything was copied, and the last buffer is given late, never, or fails once it is closed.
        #[test]
        fn a_phrase_ends_when_its_last_buffer_is_given() {
            struct Output {
                given: std::cell::Cell<u64>,
                closed: u8,
                late_failure: bool,
            }
            impl Given for Output {
                fn given(&self) -> u64 {
                    self.given.get()
                }
                fn close(&mut self) -> Outcome {
                    self.closed += 1;
                    Ok(())
                }
                fn cause(&self) -> Option<FailureOutput> {
                    (self.late_failure && self.closed > 0).then_some(FailureOutput::Protocol)
                }
            }
            let end = |given_at: Option<usize>, late_failure| -> Outcome {
                let mut output = Output {
                    given: std::cell::Cell::new(7),
                    closed: 0,
                    late_failure,
                };
                wait_last_given(&output, |attempt| {
                    for turn in 0..5 {
                        if given_at == Some(turn) {
                            output.given.set(8);
                        }
                        if attempt()?.is_some() {
                            return Ok(());
                        }
                    }
                    Err("audio.plazo_voz_salida".into())
                })?;
                close_checked(&mut output, || Ok(()))
            };
            assert!(end(Some(3), false).is_ok());
            let message = |outcome: Outcome| outcome.unwrap_err().to_string();
            assert!(message(end(None, false)).contains("plazo"));
            assert!(message(end(Some(3), true)).contains("audio.entrega_fallida"));
        }

        #[test]
        fn old_audio_copied_when_consumption_resumes_is_rejected() {
            let counters = Counters::default();
            counters.copied_paused.store(128, Ordering::Release);
            assert!(check_nothing_copied(&counters, 192).is_err());
            assert!(check_nothing_copied(&counters, 128).is_ok());
        }
    }
}

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}

#[cfg(not(target_os = "linux"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    Err("audio.prueba_voz_requiere_linux".into())
}
