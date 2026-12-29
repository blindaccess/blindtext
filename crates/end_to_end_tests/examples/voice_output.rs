//! connects real espeak pcm to the native pipewire output stream.

#[cfg(target_os = "linux")]
#[path = "support/callback_measurement.rs"]
mod callback_measurement;

#[cfg(target_os = "linux")]
#[path = "support/consumer_hold.rs"]
mod consumer_hold;

#[cfg(target_os = "linux")]
mod linux {
    use std::error::Error;
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::thread::{self, ThreadId};
    use std::time::{Duration, Instant};

    use super::callback_measurement::{MeasurementCallback, ResultMeasurement};
    use super::consumer_hold::ConsumerHold;
    use application_layer::{
        AudioOutput, ChunkSpeech, CutSpeech, CutoffImmediate, ErrorCutoff, SpeechEngine,
    };
    use domain::Priority;
    use ffi_espeak::PreparationEspeak;
    use ffi_linux::AllocatorCounter;
    use ffi_pipewire::{
        ConfigurationOutput, LibraryPipewire, ProcessAudio, StateOutput, StreamOutput,
    };
    use infrastructure_audio::{ControlAudio, ProcessorAudio, ProducerAudio, create_stream_audio};
    use infrastructure_speech::ErrorEngineSpeech;
    use infrastructure_speech::{ConfigurationEspeak, ControlSpeech, Espeak};

    const SIZE_PCM: usize = 512;
    const SAMPLES_FADE: usize = 96;
    const PHRASE: &str = "prueba de voz del lector de pantalla";

    #[global_allocator]
    static ALLOCATOR: AllocatorCounter = AllocatorCounter;

    #[derive(Default)]
    struct Counters {
        callbacks: AtomicU64,
        samples: AtomicU64,
        copied_items: AtomicU64,
        dropped_items: AtomicU64,
        no_zero: AtomicU64,
        unacceptable: AtomicBool,
        destroyed: AtomicU64,
        destructor_other_thread: AtomicBool,
        measurement: ResultMeasurement,
        hold: ConsumerHold,
        /// What had been copied when the hold was confirmed.
        copied_paused: AtomicU64,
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

    #[derive(Clone, Copy, Default)]
    struct BaseAudio {
        copied_items: u64,
        no_zero: u64,
    }

    struct SummaryCutoff {
        pcm_pending: usize,
        audio_discarded: u64,
        old_copied: u64,
        old_accepted: u64,
        base: BaseAudio,
    }

    #[derive(Clone, Copy)]
    struct ControlsCutoff<'a> {
        voice: &'a ControlSpeech,
        audio: &'a ControlAudio,
    }

    impl ProcessAudio for ProcessorMeasured {
        fn execute_processing(&mut self, output_result: &mut [f32]) {
            let mut _guard_measurement = self.measurement.guard_unwind();
            _guard_measurement = self
                .measurement
                .before_of_process(&self.counters.measurement, self.cycle == 1);
            let (copied, dropped) = if self.counters.hold.keeps_silent() {
                output_result.fill(0.0);
                (0, 0)
            } else {
                let summary = self.processor.execute_processing(output_result);
                (summary.copied_items, summary.dropped_items)
            };
            let mut no_zero = 0_u64;
            for demonstration in output_result.iter().copied() {
                if !demonstration.is_finite() || demonstration.abs() > 1.0 {
                    self.counters.unacceptable.store(true, Ordering::Relaxed);
                }
                if demonstration != 0.0 {
                    no_zero += 1;
                }
            }
            self.counters.no_zero.fetch_add(no_zero, Ordering::Relaxed);
            self.counters
                .copied_items
                .fetch_add(copied as u64, Ordering::Relaxed);
            self.counters
                .dropped_items
                .fetch_add(dropped as u64, Ordering::Relaxed);
            self.counters
                .samples
                .fetch_add(output_result.len() as u64, Ordering::Relaxed);
            self.counters.callbacks.fetch_add(1, Ordering::Release);
        }
    }

    impl Drop for ProcessorMeasured {
        fn drop(&mut self) {
            self.counters.destructor_other_thread.store(
                thread::current().id() != self.thread_control,
                Ordering::Release,
            );
            self.counters.destroyed.fetch_add(1, Ordering::Release);
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum FailureWriting<E> {
        Output(E),
        AcceptanceExceeded,
    }

    struct PcmPending {
        samples: [f32; SIZE_PCM],
        sequence_length: usize,
        item_position: usize,
        completed_record: bool,
    }

    impl PcmPending {
        fn new() -> Self {
            Self {
                samples: [0.0; SIZE_PCM],
                sequence_length: 0,
                item_position: 0,
                completed_record: false,
            }
        }

        fn load_data(&mut self, source_object: &[f32], audio_chunk: ChunkSpeech) -> Result<(), ()> {
            if !self.blank()
                || self.completed_record
                || audio_chunk.samples > source_object.len()
                || audio_chunk.samples > self.samples.len()
            {
                return Err(());
            }
            self.samples[..audio_chunk.samples]
                .copy_from_slice(&source_object[..audio_chunk.samples]);
            self.sequence_length = audio_chunk.samples;
            self.item_position = 0;
            self.completed_record = audio_chunk.completed_record;
            Ok(())
        }

        fn discard_item(&mut self) -> usize {
            let pending_items = self.sequence_length - self.item_position;
            self.sequence_length = 0;
            self.item_position = 0;
            self.completed_record = false;
            pending_items
        }

        fn remaining(&self) -> &[f32] {
            &self.samples[self.item_position..self.sequence_length]
        }

        fn blank(&self) -> bool {
            self.item_position == self.sequence_length
        }

        fn finished_job(&self) -> bool {
            self.completed_record && self.blank()
        }

        fn author<S: AudioOutput>(
            &mut self,
            output_result: &mut S,
        ) -> Result<usize, FailureWriting<S::Error>> {
            let remaining = self.remaining();
            let accepted_items = output_result
                .author(remaining)
                .map_err(FailureWriting::Output)?;
            if accepted_items > remaining.len() {
                return Err(FailureWriting::AcceptanceExceeded);
            }
            self.item_position += accepted_items;
            Ok(accepted_items)
        }
    }

    // cleaning up before propagating a failure prevents reusing stale pcm when recovering.
    fn cut_and_clear<V: CutoffImmediate, A: CutoffImmediate>(
        pending: &mut PcmPending,
        voice: &V,
        audio: &A,
    ) -> Result<usize, ErrorCutoff<V::Error, A::Error>> {
        let outcome = CutSpeech::with_controls(voice, audio);
        let dropped_items = pending.discard_item();
        outcome.map(|()| dropped_items)
    }

    pub fn execute() -> Result<(), Box<dyn Error>> {
        // espeak claims its global cycle before creating any other thread of the backend.
        let preparation = PreparationEspeak::new()?;
        let mut engine = Espeak::make(preparation, ConfigurationEspeak::default())?;
        let frequency = engine.frequency();
        if frequency == 0 {
            return Err(std::io::Error::other("voz.frecuencia_invalida").into());
        }
        let library = LibraryPipewire::load_data()?;
        let test_cutoff =
            std::env::var("BLINDTEXT_PROBAR_CORTE_VOZ").is_ok_and(|input_value| input_value == "1");
        for cycle in 1..=2 {
            check_cycle(library, &mut engine, frequency, cycle, test_cutoff)?;
        }
        drop(engine);
        println!(
            "salida nula comprobada ciclos 2; reservas rust medidas, sin latencia ni malloc c"
        );
        Ok(())
    }

    #[allow(clippy::too_many_lines)]
    fn check_cycle(
        library: LibraryPipewire,
        engine: &mut Espeak,
        frequency: u32,
        cycle: u8,
        test_cutoff: bool,
    ) -> Result<(), Box<dyn Error>> {
        let counters = Arc::new(Counters::default());
        let (control, mut producer, processor) = create_stream_audio::<64>(128)?;
        let mark = control
            .current_item()
            .ok_or_else(|| std::io::Error::other("audio.marca_inicial_ausente"))?;
        producer.prepare_generation(&mark)?;
        let processor = processor.with_fade_cutoff(SAMPLES_FADE)?;
        let receiver = ProcessorMeasured {
            processor,
            counters: Arc::clone(&counters),
            thread_control: thread::current().id(),
            cycle,
            measurement: MeasurementCallback::default(),
        };
        let gate = prepare_gate(cycle)?;
        println!("voz frecuencia {frequency} ciclo {cycle}");
        std::io::stdout().flush()?;
        let configuration = ConfigurationOutput::new(frequency, 128 * u32::from(cycle), 4096)?;
        let mut audio_stream = StreamOutput::new(&library, configuration, receiver)?;
        println!("salida preparada pid {} ciclo {cycle}", std::process::id());
        std::io::stdout().flush()?;
        let upper_bound = Instant::now() + Duration::from_secs(8);
        wait_gate(&audio_stream, &gate, upper_bound)?;
        let mut pending = PcmPending::new();
        let control_speech = engine.control();
        let mut reading = StateReading::new(&counters);
        let cutoff = if test_cutoff {
            Some(cut_speech_and_confirm(
                engine,
                ControlsCutoff {
                    voice: &control_speech,
                    audio: &control,
                },
                &mut producer,
                &audio_stream,
                &mut pending,
                &mut reading,
                upper_bound,
            )?)
        } else {
            None
        };
        let base = cutoff
            .as_ref()
            .map_or(BaseAudio::default(), |cutoff| cutoff.base);
        engine.launch(PHRASE, Priority::Removal)?;
        let (synthesized, accepted_items) = feed_output(
            engine,
            &mut producer,
            &audio_stream,
            &mut reading,
            &mut pending,
            base,
            upper_bound,
        )?;
        if matches!(
            audio_stream.current_status(),
            StateOutput::Error | StateOutput::ClosedItem
        ) {
            return Err(std::io::Error::other("audio.flujo_detendido").into());
        }
        let processed_items = audio_stream.processed_items();
        audio_stream.shut()?;
        audio_stream.shut()?;
        let callbacks_closed = counters.callbacks.load(Ordering::Acquire);
        thread::sleep(Duration::from_millis(20));
        if counters.callbacks.load(Ordering::Acquire) != callbacks_closed {
            return Err(std::io::Error::other("audio.callback_despues_del_cierre").into());
        }
        drop(audio_stream);
        drop(producer);
        validate_after_of_shutdown(
            &counters,
            reading.whole(engine, synthesized),
            accepted_items,
            processed_items,
            base,
            cycle,
        )?;
        inform_cutoff(cycle, cutoff);
        println!(
            "avisos recuperables del motor ciclo {cycle}: {}",
            reading.alerts
        );
        println!(
            "voz nativa comprobada ciclo {cycle} frecuencia {frequency} sintetizadas {synthesized} aceptadas {accepted_items} copiadas {} no_cero {}",
            counters.copied_items.load(Ordering::Acquire) - base.copied_items,
            counters.no_zero.load(Ordering::Acquire) - base.no_zero
        );
        let reservations = counters
            .measurement
            .reservations_rust
            .load(Ordering::Acquire);
        println!("reservas ciclo {cycle} rust {reservations} callbacks_completos 2");
        println!(
            "salida cerrada ciclo {cycle} callbacks {callbacks_closed} procesadas {processed_items} muestras {}",
            counters.samples.load(Ordering::Acquire)
        );
        std::io::stdout().flush()?;
        Ok(())
    }

    fn inform_cutoff(cycle: u8, cutoff: Option<SummaryCutoff>) {
        if let Some(cutoff) = cutoff {
            println!(
                "corte voz comprobado ciclo {cycle} pcm_pendiente {} audio_descartado {} antiguas_copiadas {} antiguas_aceptadas {}",
                cutoff.pcm_pending, cutoff.audio_discarded, cutoff.old_copied, cutoff.old_accepted
            );
        }
    }

    fn cut_speech_and_confirm(
        engine: &mut Espeak,
        controls: ControlsCutoff<'_>,
        producer: &mut ProducerAudio<64>,
        audio_stream: &StreamOutput<ProcessorMeasured>,
        pending: &mut PcmPending,
        current_status: &mut StateReading<'_>,
        upper_bound: Instant,
    ) -> Result<SummaryCutoff, Box<dyn Error>> {
        let old_accepted = prime_speech_old(
            engine,
            producer,
            audio_stream,
            current_status,
            pending,
            upper_bound,
        )?;
        let pcm_pending = pending.remaining().len();
        if pcm_pending == 0 {
            return Err(std::io::Error::other("voz.pendiente_viejo_ausente").into());
        }
        let cleaned = cut_and_clear(pending, controls.voice, controls.audio)
            .map_err(|_| std::io::Error::other("voz.corte_incompleto"))?;
        if cleaned != pcm_pending || !pending.blank() {
            return Err(std::io::Error::other("voz.pendiente_viejo_no_limpiado").into());
        }
        let callbacks_to_the_cutoff = current_status.counters.callbacks.load(Ordering::Acquire);
        wait_end_speech_cut(engine, audio_stream, current_status, upper_bound)?;
        let (old_copied, audio_discarded, no_zero) = wait_audio_discarded(
            audio_stream,
            current_status.counters,
            callbacks_to_the_cutoff,
            upper_bound,
        )?;
        if audio_discarded == 0 || old_copied.checked_add(audio_discarded) != Some(old_accepted) {
            return Err(std::io::Error::other("audio.corte_pcm_incompleto").into());
        }
        let base = BaseAudio {
            copied_items: old_copied,
            no_zero,
        };
        let mark_new = controls
            .audio
            .current_item()
            .ok_or_else(|| std::io::Error::other("audio.marca_nueva_ausente"))?;
        producer.prepare_generation(&mark_new)?;
        Ok(SummaryCutoff {
            pcm_pending,
            audio_discarded,
            old_copied,
            old_accepted,
            base,
        })
    }

    // Old audio copied when the consumption resumes is not excused by dropping the rest.
    fn check_nothing_copied(counters: &Counters, copied: u64) -> Result<(), std::io::Error> {
        if copied != counters.copied_paused.load(Ordering::Acquire) {
            return Err(std::io::Error::other("audio.pcm_viejo_copiado_tras_corte"));
        }
        Ok(())
    }

    fn prime_speech_old(
        engine: &mut Espeak,
        producer: &mut ProducerAudio<64>,
        audio_stream: &StreamOutput<ProcessorMeasured>,
        current_status: &mut StateReading<'_>,
        pending: &mut PcmPending,
        upper_bound: Instant,
    ) -> Result<u64, Box<dyn Error>> {
        engine.launch(
            "anuncio anterior largo para llenar las colas de voz y audio antes del corte",
            Priority::Removal,
        )?;
        let mut pcm = [0.0_f32; SIZE_PCM];
        let mut accepted_items = 0_u64;
        let mut holding = false;
        loop {
            check_timeout_stream(audio_stream, upper_bound)?;
            if pending.blank() {
                if pending.finished_job() {
                    return Err(std::io::Error::other("voz.frase_vieja_fue_corta").into());
                }
                let audio_chunk = read_chunk(&mut pcm, current_status, |destination| {
                    engine.synthesize(destination)
                })?;
                if audio_chunk.samples > pcm.len() {
                    return Err(std::io::Error::other("voz.trozo_mayor_que_destino").into());
                }
                pending
                    .load_data(&pcm, audio_chunk)
                    .map_err(|()| std::io::Error::other("voz.protocolo_pcm_invalido"))?;
                if audio_chunk.samples == 0 {
                    thread::sleep(Duration::from_millis(1));
                }
                continue;
            }
            let accepted_now = match pending.author(producer) {
                Ok(accepted_items) => accepted_items,
                Err(FailureWriting::Output(error)) => return Err(error.into()),
                Err(FailureWriting::AcceptanceExceeded) => {
                    return Err(std::io::Error::other("audio.aceptacion_fuera_de_rango").into());
                }
            };
            accepted_items = accepted_items.saturating_add(accepted_now as u64);
            if accepted_now == 0 {
                let counters = current_status.counters;
                if is_primed(counters, &mut holding, audio_stream, upper_bound)? {
                    return Ok(accepted_items);
                }
                thread::sleep(Duration::from_millis(1));
            }
        }
    }

    // Whether the queue is full behind a consumer that is held, which it holds the first time.
    fn is_primed(
        counters: &Counters,
        holding: &mut bool,
        audio_stream: &StreamOutput<ProcessorMeasured>,
        upper_bound: Instant,
    ) -> Result<bool, Box<dyn Error>> {
        if counters.callbacks.load(Ordering::Acquire) == 0
            || counters.no_zero.load(Ordering::Acquire) == 0
        {
            return Ok(false);
        }
        if *holding {
            return Ok(true);
        }
        hold_consumer(&counters.hold, audio_stream, upper_bound)?;
        let copied = counters.copied_items.load(Ordering::Acquire);
        counters.copied_paused.store(copied, Ordering::Release);
        *holding = true;
        Ok(false)
    }

    // Stop the consumption and wait until a callback has seen the order.
    fn hold_consumer(
        hold: &ConsumerHold,
        audio_stream: &StreamOutput<ProcessorMeasured>,
        upper_bound: Instant,
    ) -> Result<(), Box<dyn Error>> {
        let before = hold.hold();
        while !hold.is_confirmed(before) {
            check_timeout_stream(audio_stream, upper_bound)?;
            thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    }

    fn wait_end_speech_cut(
        engine: &mut Espeak,
        audio_stream: &StreamOutput<ProcessorMeasured>,
        current_status: &mut StateReading<'_>,
        upper_bound: Instant,
    ) -> Result<(), Box<dyn Error>> {
        // the cut is done, so what was queued can be consumed
        current_status.counters.hold.release();
        let mut pcm = [0.0_f32; SIZE_PCM];
        loop {
            check_timeout_stream(audio_stream, upper_bound)?;
            let audio_chunk = read_chunk(&mut pcm, current_status, |destination| {
                engine.synthesize(destination)
            })?;
            if audio_chunk.samples > pcm.len() {
                return Err(std::io::Error::other("voz.trozo_mayor_que_destino").into());
            }
            if audio_chunk.samples > 0 {
                return Err(std::io::Error::other("voz.pcm_viejo_tras_corte").into());
            }
            if audio_chunk.completed_record {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn wait_audio_discarded(
        audio_stream: &StreamOutput<ProcessorMeasured>,
        counters: &Counters,
        callbacks_to_the_cutoff: u64,
        upper_bound: Instant,
    ) -> Result<(u64, u64, u64), Box<dyn Error>> {
        let mut previous = None;
        let mut callback_previous = callbacks_to_the_cutoff;
        loop {
            check_timeout_stream(audio_stream, upper_bound)?;
            let callbacks = counters.callbacks.load(Ordering::Acquire);
            let dropped_items = counters.dropped_items.load(Ordering::Acquire);
            let copied_items = counters.copied_items.load(Ordering::Acquire);
            let no_zero = counters.no_zero.load(Ordering::Acquire);
            if callbacks > callbacks_to_the_cutoff && dropped_items > 0 {
                let current_item = (copied_items, dropped_items, no_zero);
                if callbacks > callback_previous && previous == Some(current_item) {
                    check_nothing_copied(counters, copied_items)?;
                    return Ok(current_item);
                }
                previous = Some(current_item);
                callback_previous = callbacks;
            }
            thread::sleep(Duration::from_millis(1));
        }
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

    fn feed_output(
        engine: &mut Espeak,
        producer: &mut ProducerAudio<64>,
        audio_stream: &StreamOutput<ProcessorMeasured>,
        current_status: &mut StateReading<'_>,
        pending: &mut PcmPending,
        base: BaseAudio,
        upper_bound: Instant,
    ) -> Result<(u64, u64), Box<dyn Error>> {
        let mut pcm = [0.0_f32; SIZE_PCM];
        let mut synthesized = 0_u64;
        let mut accepted_items = 0_u64;
        loop {
            check_timeout_stream(audio_stream, upper_bound)?;
            if pending.finished_job() {
                break;
            }
            if pending.blank() {
                let audio_chunk = read_chunk(&mut pcm, current_status, |destination| {
                    engine.synthesize(destination)
                })?;
                if audio_chunk.samples > pcm.len() {
                    return Err(std::io::Error::other("voz.trozo_mayor_que_destino").into());
                }
                synthesized = synthesized.saturating_add(audio_chunk.samples as u64);
                pending
                    .load_data(&pcm, audio_chunk)
                    .map_err(|()| std::io::Error::other("voz.protocolo_pcm_invalido"))?;
                if audio_chunk.samples == 0 {
                    thread::sleep(Duration::from_millis(1));
                }
                continue;
            }
            match pending.author(producer) {
                Ok(quantity) => {
                    accepted_items = accepted_items.saturating_add(quantity as u64);
                    if quantity == 0 {
                        thread::sleep(Duration::from_millis(1));
                    }
                }
                Err(FailureWriting::Output(error)) => return Err(error.into()),
                Err(FailureWriting::AcceptanceExceeded) => {
                    return Err(std::io::Error::other("audio.aceptacion_fuera_de_rango").into());
                }
            }
        }
        wait_consumption(
            audio_stream,
            current_status.counters,
            accepted_items,
            base,
            upper_bound,
        )?;
        Ok((synthesized, accepted_items))
    }

    fn wait_consumption(
        audio_stream: &StreamOutput<ProcessorMeasured>,
        counters: &Counters,
        accepted_items: u64,
        base: BaseAudio,
        upper_bound: Instant,
    ) -> Result<(), Box<dyn Error>> {
        loop {
            check_timeout_stream(audio_stream, upper_bound)?;
            let copied_items = counters.copied_items.load(Ordering::Acquire);
            let callbacks = counters.callbacks.load(Ordering::Acquire);
            let measurement_finished = counters
                .measurement
                .measurement_finished
                .load(Ordering::Acquire);
            let copied_new = copied_items.saturating_sub(base.copied_items);
            let no_zero_new = counters
                .no_zero
                .load(Ordering::Acquire)
                .saturating_sub(base.no_zero);
            if accepted_items > 0
                && copied_new == accepted_items
                && no_zero_new > 0
                && callbacks >= 4
                && measurement_finished
            {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn check_timeout_stream(
        audio_stream: &StreamOutput<ProcessorMeasured>,
        upper_bound: Instant,
    ) -> Result<(), Box<dyn Error>> {
        if Instant::now() >= upper_bound {
            return Err(std::io::Error::other("audio.plazo_voz_salida").into());
        }
        if matches!(
            audio_stream.current_status(),
            StateOutput::Error | StateOutput::ClosedItem
        ) {
            return Err(std::io::Error::other("audio.flujo_detendido").into());
        }
        Ok(())
    }

    fn wait_gate(
        audio_stream: &StreamOutput<ProcessorMeasured>,
        gate: &Path,
        upper_bound: Instant,
    ) -> Result<(), Box<dyn Error>> {
        loop {
            if gate.is_file() {
                return Ok(());
            }
            if Instant::now() >= upper_bound {
                return Err(std::io::Error::other("audio.plazo_enlace_pipewire").into());
            }
            if matches!(
                audio_stream.current_status(),
                StateOutput::Error | StateOutput::ClosedItem
            ) {
                return Err(std::io::Error::other("audio.flujo_detendido").into());
            }
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn validate_after_of_shutdown(
        counters: &Counters,
        synthesized: u64,
        accepted_items: u64,
        processed_items: u64,
        base: BaseAudio,
        cycle: u8,
    ) -> Result<(), Box<dyn Error>> {
        if counters
            .measurement
            .error_measurement
            .load(Ordering::Acquire)
            || !counters
                .measurement
                .measurement_finished
                .load(Ordering::Acquire)
        {
            return Err(std::io::Error::other("audio.medicion_invalida").into());
        }
        let copied_new = counters
            .copied_items
            .load(Ordering::Acquire)
            .saturating_sub(base.copied_items);
        let no_zero_new = counters
            .no_zero
            .load(Ordering::Acquire)
            .saturating_sub(base.no_zero);
        if counters.unacceptable.load(Ordering::Acquire)
            || synthesized == 0
            || accepted_items != synthesized
            || copied_new != accepted_items
            || no_zero_new == 0
            || no_zero_new > copied_new
            || counters.callbacks.load(Ordering::Acquire) < 4
            || processed_items == 0
            || counters.destroyed.load(Ordering::Acquire) != 1
            || counters.destructor_other_thread.load(Ordering::Acquire)
        {
            return Err(std::io::Error::other("audio.voz_nativa_incompleta").into());
        }
        let reservations = counters
            .measurement
            .reservations_rust
            .load(Ordering::Acquire);
        if (cycle == 1 && reservations == 0) || (cycle == 2 && reservations != 0) {
            return Err(std::io::Error::other("audio.reservas_rust_inesperadas").into());
        }
        Ok(())
    }

    fn prepare_gate(cycle: u8) -> Result<PathBuf, Box<dyn Error>> {
        let runtime = PathBuf::from(std::env::var("XDG_RUNTIME_DIR")?);
        let parent_private = runtime
            .parent()
            .and_then(Path::file_name)
            .and_then(|object_name| object_name.to_str())
            .is_some_and(|object_name| object_name.starts_with("blindtext-sesion-audio."));
        if !runtime.is_absolute()
            || !runtime.is_dir()
            || runtime
                .file_name()
                .is_none_or(|object_name| object_name != "runtime")
            || !parent_private
        {
            return Err(std::io::Error::other("audio.runtime_no_privado").into());
        }
        let gate = runtime.join(format!("salida-enlazada-{cycle}"));
        if gate.exists() {
            return Err(std::io::Error::other("audio.gate_preexistente").into());
        }
        Ok(gate)
    }

    #[cfg(test)]
    mod tests_pcm {
        use super::*;

        #[test]
        fn recoverable_notices_do_not_suppress_next_pcm() {
            use ffi_espeak::ErrorEspeak;

            let counters = Counters::default();
            let mut current_status = StateReading::new(&counters);
            let faults = [
                ErrorEngineSpeech::AnnouncementDiscarded { id: 3 },
                ErrorEngineSpeech::AnnouncementFailed {
                    id: 4,
                    source_object: ErrorEspeak::State {
                        operation: "sintetizar",
                        current_status: -1,
                    },
                },
                ErrorEngineSpeech::FailureSetting {
                    submission: 5,
                    source_object: ErrorEspeak::State {
                        operation: "tono",
                        current_status: 22,
                    },
                },
            ];
            for error in faults {
                let mut destination = [7.0_f32; 4];
                let audio_chunk =
                    read_chunk(&mut destination, &mut current_status, move |_| Err(error)).unwrap();
                assert_eq!(
                    audio_chunk,
                    ChunkSpeech {
                        samples: 0,
                        completed_record: false
                    }
                );
                assert_eq!(destination, [7.0; 4]);
            }
            assert_eq!(current_status.alerts, 3);

            let mut destination = [0.0_f32; 4];
            let audio_chunk = read_chunk(&mut destination, &mut current_status, |destination| {
                destination[..2].copy_from_slice(&[0.25, -0.5]);
                Ok(ChunkSpeech {
                    samples: 2,
                    completed_record: true,
                })
            })
            .unwrap();
            assert_eq!(
                audio_chunk,
                ChunkSpeech {
                    samples: 2,
                    completed_record: true
                }
            );
            assert_eq!(&destination[..2], &[0.25, -0.5]);
            assert_eq!(current_status.alerts, 3);

            assert!(matches!(
                read_chunk(&mut destination, &mut current_status, |_| Err(
                    ErrorEngineSpeech::Disconnected
                )),
                Err(ErrorEngineSpeech::Disconnected)
            ));
        }

        #[test]
        fn old_audio_copied_when_consumption_resumes_is_rejected() {
            let counters = Counters::default();
            counters.copied_paused.store(128, Ordering::Release);
            assert!(check_nothing_copied(&counters, 192).is_err());
            assert!(check_nothing_copied(&counters, 128).is_ok());
        }

        struct OutputFalse {
            approve: [usize; 4],
            calls: usize,
            received_items: [f32; 8],
            quantity: usize,
        }

        impl OutputFalse {
            fn new(approve: [usize; 4]) -> Self {
                Self {
                    approve,
                    calls: 0,
                    received_items: [0.0; 8],
                    quantity: 0,
                }
            }
        }

        impl AudioOutput for OutputFalse {
            type Error = ();

            fn author(&mut self, samples: &[f32]) -> Result<usize, Self::Error> {
                let quantity = self.approve[self.calls.min(self.approve.len() - 1)];
                self.calls += 1;
                if quantity <= samples.len() {
                    self.received_items[self.quantity..self.quantity + quantity]
                        .copy_from_slice(&samples[..quantity]);
                    self.quantity += quantity;
                }
                Ok(quantity)
            }

            fn cut_off(&mut self) -> Result<(), Self::Error> {
                Ok(())
            }
        }

        #[test]
        fn preserves_partial_prefixes_and_zero_without_duplication() {
            let mut pcm = PcmPending::new();
            let source_object = [0.1, 0.2, 0.3, 0.4];
            assert!(
                pcm.load_data(
                    &source_object,
                    ChunkSpeech {
                        samples: 4,
                        completed_record: false,
                    },
                )
                .is_ok()
            );
            let mut output_result = OutputFalse::new([2, 0, 2, 0]);
            assert_eq!(pcm.author(&mut output_result), Ok(2));
            assert_eq!(pcm.remaining(), &[0.3, 0.4]);
            assert_eq!(pcm.author(&mut output_result), Ok(0));
            assert_eq!(pcm.author(&mut output_result), Ok(2));
            assert!(pcm.blank());
            assert_eq!(
                &output_result.received_items[..output_result.quantity],
                &source_object
            );
        }

        #[test]
        fn waits_for_final_acceptance_before_marking_complete() {
            let mut pcm = PcmPending::new();
            let source_object = [0.1, 0.2, 0.3];
            assert!(
                pcm.load_data(
                    &source_object,
                    ChunkSpeech {
                        samples: 3,
                        completed_record: true,
                    },
                )
                .is_ok()
            );
            let mut output_result = OutputFalse::new([1, 2, 2, 0]);
            assert!(!pcm.finished_job());
            assert_eq!(pcm.author(&mut output_result), Ok(1));
            assert!(!pcm.finished_job());
            assert_eq!(pcm.author(&mut output_result), Ok(2));
            assert!(pcm.finished_job());
        }

        #[test]
        fn rejects_acceptance_larger_than_pending_prefix() {
            let mut pcm = PcmPending::new();
            let source_object = [0.1, 0.2];
            assert!(
                pcm.load_data(
                    &source_object,
                    ChunkSpeech {
                        samples: 2,
                        completed_record: true,
                    },
                )
                .is_ok()
            );
            let mut output_result = OutputFalse::new([3, 0, 0, 0]);
            assert_eq!(
                pcm.author(&mut output_result),
                Err(FailureWriting::AcceptanceExceeded)
            );
            assert_eq!(pcm.remaining(), &source_object);
        }
        #[test]
        fn rejects_loading_next_chunk_until_empty_then_preserves_output() {
            let mut pcm = PcmPending::new();
            let first_element = [0.25, 0.5];
            let second_item = [0.75];
            assert!(
                pcm.load_data(
                    &first_element,
                    ChunkSpeech {
                        samples: 2,
                        completed_record: false,
                    },
                )
                .is_ok()
            );
            assert!(
                pcm.load_data(
                    &second_item,
                    ChunkSpeech {
                        samples: 1,
                        completed_record: true,
                    },
                )
                .is_err()
            );
            assert_eq!(pcm.remaining(), &first_element);

            let mut output_result = OutputFalse::new([2, 1, 0, 0]);
            assert_eq!(pcm.author(&mut output_result), Ok(2));
            assert!(pcm.blank());
            assert!(
                pcm.load_data(
                    &second_item,
                    ChunkSpeech {
                        samples: 1,
                        completed_record: true,
                    },
                )
                .is_ok()
            );
            assert_eq!(pcm.author(&mut output_result), Ok(1));
            assert!(pcm.finished_job());
            assert_eq!(
                &output_result.received_items[..output_result.quantity],
                &[0.25, 0.5, 0.75]
            );
        }

        struct OutputWithErrorInitial {
            calls: usize,
            received_items: [f32; 4],
            quantity: usize,
        }

        impl AudioOutput for OutputWithErrorInitial {
            type Error = ();

            fn author(&mut self, samples: &[f32]) -> Result<usize, Self::Error> {
                if self.calls == 0 {
                    self.calls += 1;
                    return Err(());
                }
                self.calls += 1;
                self.received_items[self.quantity..self.quantity + samples.len()]
                    .copy_from_slice(samples);
                self.quantity += samples.len();
                Ok(samples.len())
            }

            fn cut_off(&mut self) -> Result<(), Self::Error> {
                Ok(())
            }
        }

        #[test]
        fn output_failure_preserves_cursor_and_retries_same_pending_item() {
            let mut pcm = PcmPending::new();
            let source_object = [0.25, 0.5, 0.75];
            assert!(
                pcm.load_data(
                    &source_object,
                    ChunkSpeech {
                        samples: 3,
                        completed_record: true,
                    },
                )
                .is_ok()
            );
            let mut output_result = OutputWithErrorInitial {
                calls: 0,
                received_items: [0.0; 4],
                quantity: 0,
            };
            assert_eq!(
                pcm.author(&mut output_result),
                Err(FailureWriting::Output(()))
            );
            assert_eq!(pcm.remaining(), &source_object);
            assert_eq!(pcm.author(&mut output_result), Ok(3));
            assert!(pcm.finished_job());
            assert_eq!(
                &output_result.received_items[..output_result.quantity],
                &source_object
            );
        }

        #[test]
        fn discards_suffix_after_partial_acceptance_and_loads_only_new_generation() {
            let mut pcm = PcmPending::new();
            let previous = [0.25, 0.5, 0.75];
            let new_instance = [0.9, 1.0];
            assert!(
                pcm.load_data(
                    &previous,
                    ChunkSpeech {
                        samples: 3,
                        completed_record: false,
                    },
                )
                .is_ok()
            );
            let mut output_result = OutputFalse::new([1, 2, 0, 0]);
            assert_eq!(pcm.author(&mut output_result), Ok(1));
            assert_eq!(pcm.remaining(), &[0.5, 0.75]);
            assert_eq!(pcm.discard_item(), 2);
            assert!(pcm.blank());
            assert!(!pcm.finished_job());
            assert!(
                pcm.load_data(
                    &new_instance,
                    ChunkSpeech {
                        samples: 2,
                        completed_record: false,
                    },
                )
                .is_ok()
            );
            assert_eq!(pcm.author(&mut output_result), Ok(2));
            assert_eq!(
                &output_result.received_items[..output_result.quantity],
                &[0.25, 0.9, 1.0]
            );
        }

        #[test]
        fn discard_opens_state_even_after_pending_chunk_has_finished() {
            let mut pcm = PcmPending::new();
            let previous = [0.25, 0.5];
            let new_instance = [0.75];
            assert!(
                pcm.load_data(
                    &previous,
                    ChunkSpeech {
                        samples: 2,
                        completed_record: true,
                    },
                )
                .is_ok()
            );
            assert_eq!(pcm.discard_item(), 2);
            assert!(!pcm.finished_job());
            assert!(
                pcm.load_data(
                    &new_instance,
                    ChunkSpeech {
                        samples: 1,
                        completed_record: false,
                    },
                )
                .is_ok()
            );
            let mut output_result = OutputFalse::new([1, 0, 0, 0]);
            assert_eq!(pcm.author(&mut output_result), Ok(1));
            assert_eq!(
                &output_result.received_items[..output_result.quantity],
                &[0.75]
            );
            assert!(!pcm.finished_job());
        }

        #[test]
        fn any_control_failure_clears_pcm_and_tries_both() {
            use std::cell::Cell;
            struct ControlTest {
                fail_operation: bool,
                attempts: Cell<u8>,
            }
            impl CutoffImmediate for ControlTest {
                type Error = ();
                fn cut_off(&self) -> Result<(), ()> {
                    self.attempts.set(self.attempts.get() + 1);
                    if self.fail_operation { Err(()) } else { Ok(()) }
                }
            }
            for (fails_speech, fails_audio) in
                [(false, false), (true, false), (false, true), (true, true)]
            {
                let mut pcm = PcmPending::new();
                assert!(
                    pcm.load_data(
                        &[0.25, 0.5],
                        ChunkSpeech {
                            samples: 2,
                            completed_record: true
                        }
                    )
                    .is_ok()
                );
                let voice = ControlTest {
                    fail_operation: fails_speech,
                    attempts: Cell::new(0),
                };
                let audio = ControlTest {
                    fail_operation: fails_audio,
                    attempts: Cell::new(0),
                };
                let outcome = cut_and_clear(&mut pcm, &voice, &audio);
                if fails_speech || fails_audio {
                    let error = outcome
                        .err()
                        .unwrap_or_else(|| panic!("debía conservar el fallo"));
                    assert_eq!(error.voice.is_some(), fails_speech);
                    assert_eq!(error.audio.is_some(), fails_audio);
                } else {
                    assert_eq!(outcome, Ok(2));
                }
                assert_eq!(voice.attempts.get(), 1);
                assert_eq!(audio.attempts.get(), 1);
                assert!(pcm.blank());
                assert!(!pcm.finished_job());
            }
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
