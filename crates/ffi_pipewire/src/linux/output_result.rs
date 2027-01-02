//! Interleaved mono or stereo output for standard pipewire 1.4.x or 1.6.x. Its version and method
//! table do not authenticate the provider.

#[cfg(not(target_pointer_width = "64"))]
compile_error!("pipewire salida requiere arquitectura de 64 bits");

mod abi;
mod callback;
mod construction;
mod context;
mod control;
mod native_api;
mod resources;
mod thread_join;
mod types;

use std::sync::atomic::Ordering;

use context::recover_processor;
use resources::Resources;

pub use types::{
    ErrorCreationOutput, ErrorStream, FailureOutput, ProcessAudio, StateOutput, TimeOutput,
};

pub struct StreamOutput<P: ProcessAudio> {
    resources: Option<Resources<P>>,
    quarantine: bool,
    failure_final: Option<FailureOutput>,
    processed_final: u64,
    delivered_final: u64,
}

impl<P: ProcessAudio> StreamOutput<P> {
    #[must_use]
    pub fn current_status(&self) -> StateOutput {
        if self.quarantine {
            return StateOutput::Error;
        }
        self.resources
            .as_ref()
            .map_or(StateOutput::ClosedItem, |r| r.context.state_current())
    }

    /// How many times the stream started. The graph starts it again when it moves to
    /// another output, and so does [`Self::set_active`].
    #[must_use]
    pub fn starts(&self) -> u32 {
        self.resources
            .as_ref()
            .map_or(0, |r| r.context.starts.load(Ordering::Acquire))
    }

    #[must_use]
    pub fn processed_items(&self) -> u64 {
        self.resources.as_ref().map_or(self.processed_final, |r| {
            r.context.processed_items.load(Ordering::Acquire)
        })
    }

    /// Buffers with executed DSP and confirmed queue, even after closing. A negative queue does not
    /// confirm progress even if it transferred the buffer.
    #[must_use]
    pub fn provided(&self) -> u64 {
        self.resources.as_ref().map_or(self.delivered_final, |r| {
            r.context.provided.load(Ordering::Acquire)
        })
    }

    /// Returns the specific cause without accessing the RT thread's processor. Includes DSP
    /// failures since the current transport was created, not those of earlier streams.
    #[must_use]
    pub fn cause_failure(&self) -> Option<FailureOutput> {
        if self.quarantine {
            return Some(FailureOutput::Protocol);
        }
        self.resources
            .as_ref()
            .and_then(|r| r.context.cause_failure())
            .or(self.failure_final)
    }

    /// # Errors
    /// If the barrier is not confirmed, keeps all resources in quarantine. May wait for the native
    /// thread or the processor and does not offer a hard deadline. The same RT cycle captured at
    /// creation must be kept without foreign start/stop; the contextual `ThreadUtils` provider
    /// remains alive until the join finishes.
    pub fn shut(&mut self) -> Result<(), ErrorStream> {
        self.close_and_recover().map(drop)
    }

    /// Closes with the same barrier as `shut` and returns the processor once.
    /// # Errors
    /// If the barrier is not confirmed, does not return the processor and keeps quarantine. May
    /// block and does not offer a hard deadline. Does not interpret processor failures.
    pub fn close_and_recover(&mut self) -> Result<Option<P>, ErrorStream> {
        if self.quarantine {
            return Err(ErrorStream::Obstacle);
        }
        let Some(mut r) = self.resources.take() else {
            return Ok(None);
        };
        r.context.close_out.store(true, Ordering::Release);
        // No control lock is held during the joins.
        r.event_loop.halt();
        // SAFETY: the control thread has already joined, and RT is joined only in the own loop.
        if !r.has_own_loop() || !unsafe { r.join_rt() } {
            // The ordinary drop keeps the full native set.
            self.quarantine = true;
            return Err(ErrorStream::Obstacle);
        }
        // SAFETY: both threads joined.
        let context = unsafe { r.destroy() };
        // After all callbacks, keep the more serious simultaneous errors.
        self.failure_final = context.cause_failure();
        self.processed_final = context.processed_items.load(Ordering::Acquire);
        self.delivered_final = context.provided.load(Ordering::Acquire);
        Ok(Some(recover_processor(context)))
    }
}
impl<P: ProcessAudio> Drop for StreamOutput<P> {
    fn drop(&mut self) {
        let _ = self.shut();
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod test_suite {
    use super::abi::{BufferPw, BufferSpa, Chunk, Dataset, Pod};
    use super::callback::{deliver_buffer, execute_processing, populate, register_result_buffer};
    use super::context::{Context, STATE_PLAYING, change_format, state_transition};
    use super::control::read_time_with;
    use super::native_api::{configuration_loop_unique, version_admitted};
    use super::resources::Published;
    use super::thread_join::{MethodsThreadSpa, UnionThread, join_registered};
    use super::types::{check_processor, validate_processor};
    use super::*;
    use crate::linux::configuration::ConfigurationOutput;
    use crate::linux::value_format::FormatAudio;
    use std::cell::UnsafeCell;
    use std::ffi::{c_int, c_void};
    use std::ptr::NonNull;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicU32, AtomicU64};
    use std::{mem, ptr};

    #[test]
    fn single_loop_accepts_canonical_default() {
        assert!(configuration_loop_unique(None, None));
        assert!(configuration_loop_unique(None, Some(b"1")));
    }

    #[test]
    fn unique_loop_rejects_arrays_and_unverified_counts() {
        for array in [b"".as_slice(), b"[]", b"[{}]", b"[{},{}]"] {
            assert!(!configuration_loop_unique(Some(array), None));
            assert!(!configuration_loop_unique(Some(array), Some(b"1")));
        }
        let quantities: &[&[u8]] = &[
            b"",
            b"0",
            b"2",
            b"-1",
            b"01",
            b"+1",
            b" 1",
            b"1 ",
            b"1.0",
            b"999999999999999999999",
        ];
        for quantity in quantities {
            assert!(!configuration_loop_unique(None, Some(quantity)));
        }
    }

    struct ProviderUnion {
        calls: AtomicU64,
        outcome: c_int,
    }
    unsafe extern "C" fn join_test(
        project_data: *mut c_void,
        _thread: *mut c_void,
        _return: *mut *mut c_void,
    ) -> c_int {
        // SAFETY: each test keeps the local provider alive during all calls.
        let provider = unsafe { &*project_data.cast::<ProviderUnion>() };
        provider.calls.fetch_add(1, Ordering::Relaxed);
        provider.outcome
    }
    fn union_test(provider: &ProviderUnion) -> Published<UnionThread> {
        UnionThread::new(
            join_test,
            ptr::from_ref(provider).cast_mut().cast(),
            NonNull::dangling(),
        )
    }
    // Double of the native behavior: uses the installed public interface and discards the
    // provider's return value, as pw_data_loop_stop 1.4/1.6 does.
    unsafe fn stop_test(union: &Published<UnionThread>, attempts_join: bool) -> c_int {
        if attempts_join {
            // SAFETY: stable wrapper still alive; table is our own SPA v0 prefix.
            let interface = unsafe { &union.0.as_ref().interface };
            // SAFETY: functions points to the static METODOS_UNION with this layout.
            let methods = unsafe { &*interface.returns.functions.cast::<MethodsThreadSpa>() };
            // SAFETY: join exists in our table, and the handle is opaque and owned.
            unsafe {
                methods.combine.expect("join instalado")(
                    interface.returns.project_data,
                    union.0.as_ref().threadlet.as_ptr(),
                    ptr::null_mut(),
                );
            }
        }
        0
    }

    #[test]
    fn native_exit_uses_single_fallback_when_stop_skips_join() {
        let provider = ProviderUnion {
            calls: AtomicU64::new(0),
            outcome: 0,
        };
        let union = union_test(&provider);
        // SAFETY: the test objects are alive and there is no real thread to cancel.
        unsafe {
            assert_eq!(stop_test(&union, false), 0);
            assert!(union.0.as_ref().finish_work());
            assert!(union.0.as_ref().finish_work());
            union.release_resource();
        }
        assert_eq!(provider.calls.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn already_joined_stop_skips_fallback_and_double_join() {
        let provider = ProviderUnion {
            calls: AtomicU64::new(0),
            outcome: 0,
        };
        let union = union_test(&provider);
        // SAFETY: local provider alive; the test stop only queries its own table.
        unsafe {
            assert_eq!(stop_test(&union, true), 0);
            assert!(union.0.as_ref().finish_work());
            let threadlet = union.0.as_ref().threadlet.as_ptr();
            assert_eq!(
                join_registered(union.0.as_ptr().cast(), threadlet, ptr::null_mut()),
                -22
            );
            assert!(!union.0.as_ref().finish_work());
            union.release_resource();
        }
        assert_eq!(provider.calls.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn ignored_stop_error_is_not_retried_or_counted_as_barrier() {
        let provider = ProviderUnion {
            calls: AtomicU64::new(0),
            outcome: -5,
        };
        let union = union_test(&provider);
        // SAFETY: no C code holds the wrapper; only the provider join is simulated.
        unsafe {
            assert_eq!(stop_test(&union, true), 0);
            assert!(!union.0.as_ref().finish_work());
            assert!(!union.0.as_ref().finish_work());
            union.release_resource();
        }
        assert_eq!(provider.calls.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn different_thread_union_is_not_delegated_and_remains_invalid() {
        let provider = ProviderUnion {
            calls: AtomicU64::new(0),
            outcome: 0,
        };
        let union = union_test(&provider);
        // SAFETY: the null handle is compared, never dereferenced or joined.
        unsafe {
            assert_eq!(
                join_registered(union.0.as_ptr().cast(), ptr::null_mut(), ptr::null_mut()),
                -22
            );
            assert!(!union.0.as_ref().finish_work());
            union.release_resource();
        }
        assert_eq!(provider.calls.load(Ordering::Relaxed), 0);
    }
    #[test]
    fn versions_from_1_4_are_accepted() {
        for version in [
            b"1.4.0".as_slice(),
            b"1.4.2",
            b"1.4.99",
            b"1.5.84",
            b"1.6.0",
            b"1.6.11",
            b"1.6.12",
            b"1.6.4294967295",
            b"1.8.0",
            b"1.10.2",
        ] {
            assert!(version_admitted(version));
        }
        for version in [
            b"1.3.0".as_slice(),
            b"1.6.11-custom",
            b"1.6",
            b"1.6.1.0",
            b"1.6.01",
            b"1.6.4294967296",
            b"0.3.0",
            b"2.0.0",
            b"",
        ] {
            assert!(!version_admitted(version));
        }
    }
    #[test]
    fn published_memory_survives_unwind_until_explicit_release() {
        use std::sync::atomic::AtomicUsize;
        struct Tally<'a>(&'a AtomicUsize);
        impl Drop for Tally<'_> {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
        let released_items = AtomicUsize::new(0);
        let published = Published::new(Box::new(Tally(&released_items)));
        let pointer = published.0;
        let outcome = std::panic::catch_unwind(|| {
            let property = published;
            std::hint::black_box(&property);
            panic!("simular error de control");
        });
        assert!(outcome.is_err());
        assert_eq!(released_items.load(Ordering::SeqCst), 0);
        // SAFETY: the test is the exclusive owner and did not publish the pointer to C.
        unsafe {
            drop(Box::from_raw(pointer.as_ptr()));
        }
        assert_eq!(released_items.load(Ordering::SeqCst), 1);
    }
    #[test]
    fn wake_rejects_closed_and_quarantined_without_native_calls() {
        let mut audio_stream: StreamOutput<Tone> = StreamOutput {
            resources: None,
            quarantine: false,
            failure_final: None,
            processed_final: 0,
            delivered_final: 0,
        };
        assert!(matches!(
            audio_stream.maintain_awake(true),
            Err(ErrorStream::NoAvailable)
        ));
        assert!(matches!(
            audio_stream.set_active(true),
            Err(ErrorStream::NoAvailable)
        ));
        audio_stream.quarantine = true;
        assert!(matches!(
            audio_stream.maintain_awake(false),
            Err(ErrorStream::Obstacle)
        ));
    }
    #[test]
    fn time_layout_and_native_result() {
        assert_eq!(mem::size_of::<TimeOutput>(), 64);
        let time_elapsed = read_time_with(|t| {
            t.now = -1;
            t.rate_num = 1;
            t.rate_denom = 48_000;
            t.ticks = 42;
            0
        })
        .expect("tiempo");
        assert_eq!(
            (
                time_elapsed.now,
                time_elapsed.rate_num,
                time_elapsed.rate_denom,
                time_elapsed.ticks
            ),
            (-1, 1, 48_000, 42)
        );
        assert!(matches!(
            read_time_with(|_| -5),
            Err(ErrorStream::Operation(-5))
        ));
    }
    #[test]
    fn timing_rejects_shutdown_and_quarantine() {
        let mut audio_stream: StreamOutput<Tone> = StreamOutput {
            resources: None,
            quarantine: false,
            failure_final: None,
            processed_final: 0,
            delivered_final: 0,
        };
        assert!(matches!(
            audio_stream.time_elapsed(),
            Err(ErrorStream::NoAvailable)
        ));
        audio_stream.quarantine = true;
        assert!(matches!(
            audio_stream.time_elapsed(),
            Err(ErrorStream::Obstacle)
        ));
    }
    #[test]
    fn rejects_out_of_range_configuration() {
        assert_eq!(
            ConfigurationOutput::new(48000, 128, 8192)
                .expect("mono")
                .channels(),
            1
        );
        assert_eq!(
            ConfigurationOutput::stereo(48000, 128, 8192)
                .expect("estéreo")
                .channels(),
            2
        );
        assert!(ConfigurationOutput::stereo(0, 128, 8192).is_err());
        assert!(ConfigurationOutput::stereo(48000, 0, 8192).is_err());
        assert!(ConfigurationOutput::stereo(48000, 128, 8193).is_err());
        assert!(ConfigurationOutput::new(0, 128, 8192).is_err());
        assert!(ConfigurationOutput::new(48000, 0, 8192).is_err());
        assert!(ConfigurationOutput::new(48000, 128, 8193).is_err());
    }
    #[test]
    fn wake_output_is_optional_and_preserves_dimensions() {
        for (channels, config) in [
            (
                1,
                ConfigurationOutput::new(48_000, 128, 4096).expect("mono"),
            ),
            (
                2,
                ConfigurationOutput::stereo(48_000, 128, 4096).expect("estéreo"),
            ),
        ] {
            assert!(!config.maintains_awake());
            let awake = config.with_maintain_awake(true);
            assert!(awake.maintains_awake());
            assert_eq!(awake.channels(), channels);
            assert_eq!(awake.frequency, 48_000);
            assert_eq!(awake.latency_frames, 128);
            assert_eq!(awake.maximum_frames, 4096);
            assert!(!awake.with_maintain_awake(false).maintains_awake());
        }
    }

    #[test]
    fn prevalidation_returns_same_processor_without_destroying_it() {
        use std::sync::atomic::AtomicUsize;
        struct Proprietor(Arc<AtomicUsize>);
        impl ProcessAudio for Proprietor {
            fn execute_processing(&mut self, _: &mut [f32]) {}
        }
        impl Drop for Proprietor {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }
        let destructions = Arc::new(AtomicUsize::new(0));
        let config = ConfigurationOutput::stereo(48_000, 128, 4096).expect("estereo");
        let failure = validate_processor(config, Proprietor(Arc::clone(&destructions)))
            .err()
            .expect("canales incompatibles");
        assert!(matches!(failure.error, ErrorStream::Configuration));
        assert_eq!(destructions.load(Ordering::Relaxed), 0);
        let asset_owner = failure.processor.expect("procesador conservado");
        assert!(Arc::ptr_eq(&asset_owner.0, &destructions));
        drop(asset_owner);
        assert_eq!(destructions.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn recovering_context_transfers_ownership_once() {
        use std::sync::atomic::AtomicUsize;
        struct Proprietor(Arc<AtomicUsize>);
        impl Drop for Proprietor {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }
        impl ProcessAudio for Proprietor {
            fn execute_processing(&mut self, _: &mut [f32]) {}
        }
        let destructions = Arc::new(AtomicUsize::new(0));
        let ctx = Box::new(context(Proprietor(Arc::clone(&destructions)), 16));
        let asset_owner = recover_processor(*ctx);
        assert!(Arc::ptr_eq(&asset_owner.0, &destructions));
        assert_eq!(destructions.load(Ordering::Relaxed), 0);
        drop(asset_owner);
        assert_eq!(destructions.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn closed_or_quarantined_recovery_returns_no_processor() {
        let mut audio_stream: StreamOutput<Tone> = StreamOutput {
            resources: None,
            quarantine: false,
            failure_final: None,
            processed_final: 0,
            delivered_final: 0,
        };
        assert!(matches!(audio_stream.close_and_recover(), Ok(None)));
        assert!(matches!(audio_stream.close_and_recover(), Ok(None)));
        audio_stream.quarantine = true;
        assert!(matches!(
            audio_stream.close_and_recover(),
            Err(ErrorStream::Obstacle)
        ));
        assert!(matches!(audio_stream.shut(), Err(ErrorStream::Obstacle)));
    }

    struct CapacityTest {
        greatest: usize,
    }
    impl ProcessAudio for CapacityTest {
        fn maximum_frames(&self) -> usize {
            self.greatest
        }
        fn execute_processing(&mut self, output_result: &mut [f32]) {
            output_result.fill(0.0);
        }
    }
    #[test]
    fn only_dsp_confirmed_queue_counts_as_progress() {
        let ctx = context(Tone, 2);
        register_result_buffer(&ctx, true, -32, true);
        assert_eq!(ctx.provided.load(Ordering::Acquire), 0);
        register_result_buffer(&ctx, false, 0, true);
        register_result_buffer(&ctx, true, 0, false);
        assert_eq!(ctx.provided.load(Ordering::Acquire), 0);
        register_result_buffer(&ctx, true, 0, true);
        assert_eq!(ctx.provided.load(Ordering::Acquire), 1);
    }

    #[test]
    fn dsp_capacity_is_checked_before_api_and_preserves_processor() {
        let config = ConfigurationOutput::new(48_000, 128, 4).expect("configuración válida");
        let Err(failure) = validate_processor(config, CapacityTest { greatest: 3 }) else {
            panic!("no se rechazó capacidad insuficiente");
        };
        assert!(matches!(failure.error, ErrorStream::Configuration));
        assert_eq!(
            failure.processor.expect("procesador conservado").greatest,
            3
        );
        assert!(validate_processor(config, CapacityTest { greatest: 4 }).is_ok());
        assert!(validate_processor(config, CapacityTest { greatest: 8 }).is_ok());
    }

    struct WithErrors(Arc<AtomicU64>);
    impl ProcessAudio for WithErrors {
        fn counter_errors_callback(&self) -> Option<Arc<AtomicU64>> {
            Some(Arc::clone(&self.0))
        }
        fn execute_processing(&mut self, output_result: &mut [f32]) {
            output_result.fill(0.0);
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }
    #[test]
    fn separate_diagnostic_observes_callback_and_resets_baseline_per_stream() {
        let counter = Arc::new(AtomicU64::new(7));
        let ctx = context(WithErrors(Arc::clone(&counter)), 2);
        assert_eq!(ctx.errors_processor(), 0);
        assert_eq!(ctx.state_current(), StateOutput::Playing);
        let mut output_result = [9.0_f32; 2];
        let mut c = chunk();
        let mut d = project_data(&mut output_result, &mut c);
        assert!(execute(&ctx, &mut d, 2, 1).0);
        assert_eq!(ctx.errors_processor(), 1);
        assert_eq!(ctx.state_current(), StateOutput::Error);
        drop(ctx);
        let new_item = context(WithErrors(Arc::clone(&counter)), 2);
        assert_eq!(new_item.errors_processor(), 0);
        assert_eq!(new_item.state_current(), StateOutput::Playing);
    }

    #[test]
    fn callback_delta_preserves_error_across_counter_wrap() {
        let counter = Arc::new(AtomicU64::new(u64::MAX));
        let ctx = context(WithErrors(Arc::clone(&counter)), 2);
        counter.fetch_add(1, Ordering::Relaxed);
        assert_eq!(ctx.errors_processor(), 1);
        assert_eq!(ctx.state_current(), StateOutput::Error);
    }

    struct Tone;
    impl ProcessAudio for Tone {
        fn execute_processing(&mut self, output_result: &mut [f32]) {
            output_result.fill(0.75);
        }
    }
    // Only the change to playing counts as a start.
    #[test]
    fn counts_each_start_of_the_stream() {
        let ctx = context(Tone, 2);
        for state in [1, 2, STATE_PLAYING, 2, STATE_PLAYING, -1] {
            // SAFETY: the context lives during the call, and the error is not read.
            unsafe {
                state_transition::<Tone>((&raw const ctx).cast_mut().cast(), 0, state, ptr::null());
            }
        }
        assert_eq!(ctx.starts.load(Ordering::Acquire), 2);
    }

    #[test]
    fn format_callback_publishes_distinct_and_invalidates_structure() {
        let ctx = context(Tone, 2);
        let value_format = FormatAudio::new(44_100);
        let pod = value_format.words().as_ptr().cast::<Pod>();
        // SAFETY: ctx and the full pod live during the synchronous callback.
        unsafe {
            change_format::<Tone>((&raw const ctx).cast_mut().cast(), 4, pod);
        }
        assert_eq!(ctx.cause_failure(), Some(FailureOutput::FormatDifferent));
        let ctx = context(Tone, 2);
        let words = [0_u32, 15, 0, 0];
        // SAFETY: the readable pod header indicates a body of size zero and the fixture lives.
        unsafe {
            change_format::<Tone>((&raw const ctx).cast_mut().cast(), 4, words.as_ptr().cast());
        }
        assert_eq!(ctx.cause_failure(), Some(FailureOutput::Protocol));
    }

    #[test]
    fn buffer_is_delivered_once_even_on_error() {
        use std::cell::Cell;
        let pending_queue = Cell::new(0);
        let return_code = Cell::new(0);
        let outcome = deliver_buffer(
            true,
            || {
                pending_queue.set(pending_queue.get() + 1);
                -32
            },
            || {
                return_code.set(return_code.get() + 1);
                0
            },
        );
        assert_eq!(outcome, -32);
        assert_eq!((pending_queue.get(), return_code.get()), (1, 0));
        let ctx = context(Tone, 2);
        register_result_buffer(&ctx, true, outcome, true);
        assert_eq!(ctx.cause_failure(), Some(FailureOutput::Queue(-32)));
        let outcome = deliver_buffer(
            false,
            || {
                pending_queue.set(pending_queue.get() + 1);
                0
            },
            || {
                return_code.set(return_code.get() + 1);
                -5
            },
        );
        // the rejection is what counts, and it allows another attempt
        let ctx = context(Tone, 2);
        ctx.register_entry(FailureOutput::BufferNotWritable);
        register_result_buffer(&ctx, false, outcome, true);
        assert_eq!((pending_queue.get(), return_code.get()), (1, 1));
        assert_eq!(ctx.cause_failure(), Some(FailureOutput::BufferNotWritable));
        assert!(ctx.cause_failure().is_some_and(FailureOutput::recoverable));
        assert_eq!(ctx.provided.load(Ordering::Acquire), 0);
    }

    #[test]
    fn invalid_queue_is_terminal_and_keeps_most_severe_cause() {
        let ctx = context(Tone, 2);
        register_result_buffer(&ctx, true, -22, true);
        assert_eq!(
            ctx.cause_failure(),
            Some(FailureOutput::QueueInvalidates(-22))
        );
        register_result_buffer(&ctx, true, -32, true);
        assert_eq!(
            ctx.cause_failure(),
            Some(FailureOutput::QueueInvalidates(-22))
        );
        assert!(!FailureOutput::Queue(-22).recoverable());
    }

    #[test]
    fn write_disabled_buffer_is_remote_and_memory_is_untouched() {
        let ctx = context(Tone, 2);
        let mut memory = [0.25_f32; 2];
        let mut chunk = chunk();
        let mut flat = project_data(&mut memory, &mut chunk);
        flat.flags &= !2;
        assert!(!execute(&ctx, &mut flat, 2, 1).0);
        assert_eq!(memory, [0.25; 2]);
        assert_eq!(ctx.cause_failure(), Some(FailureOutput::BufferNotWritable));
        assert!(ctx.cause_failure().is_some_and(FailureOutput::recoverable));
    }

    #[test]
    fn processor_and_bridge_errors_take_precedence_over_remote_error() {
        let counter = Arc::new(AtomicU64::new(0));
        let ctx = context(WithErrors(Arc::clone(&counter)), 2);
        ctx.register_entry(FailureOutput::FormatDifferent);
        ctx.failure_bridge.store(1, Ordering::Release);
        assert_eq!(ctx.cause_failure(), Some(FailureOutput::Bridge));
        counter.fetch_add(1, Ordering::Relaxed);
        assert_eq!(
            ctx.cause_failure(),
            Some(FailureOutput::Processor { faults: 1 })
        );
    }

    fn context<P: ProcessAudio>(processor: P, greatest: usize) -> Context<P> {
        let errors_processor = processor.counter_errors_callback();
        let errors_initial = errors_processor
            .as_ref()
            .map_or(0, |counter| counter.load(Ordering::Relaxed));
        Context {
            input_entry: execute_processing::<P>,
            failure_bridge: AtomicI32::new(0),
            processor: UnsafeCell::new(processor),
            crash: UnsafeCell::new(None),
            close_out: AtomicBool::new(false),
            failure: AtomicBool::new(false),
            cause: AtomicU64::new(0),
            busy: AtomicBool::new(true),
            value_format: AtomicBool::new(true),
            current_status: AtomicI32::new(STATE_PLAYING),
            starts: AtomicU32::new(0),
            processed_items: AtomicU64::new(0),
            provided: AtomicU64::new(0),
            errors_processor,
            errors_initial,
            stream: AtomicPtr::new(ptr::null_mut()),
            frequency: 48_000,
            greatest,
            channels: 1,
            api: None,
        }
    }
    fn execute<P: ProcessAudio>(
        ctx: &Context<P>,
        project_data: &mut Dataset,
        requested: u64,
        planes: u32,
    ) -> (bool, u64) {
        let mut spa = BufferSpa {
            n_goals: 0,
            n_datas: planes,
            goals: ptr::null_mut(),
            datas: project_data,
        };
        let mut buffer = BufferPw {
            buffer: &raw mut spa,
            user_data: ptr::null_mut(),
            size: 0,
            requested,
            time: 0,
        };
        // SAFETY: fixture owns buffer, plane, chunk and memory during the whole call; busy is set
        // as if the trampoline had acquired its guard.
        let outcome = unsafe { populate(ctx, &raw mut buffer) };
        (outcome, buffer.size)
    }
    fn chunk() -> Chunk {
        Chunk {
            offset: 77,
            size: 99,
            stride: 0,
            flags: 1,
        }
    }
    fn project_data(memory: &mut [f32], chunk: &mut Chunk) -> Dataset {
        Dataset {
            value_type: 1,
            flags: 2,
            fd: -1,
            mapoffset: 0,
            maxsize: u32::try_from(memory.len() * 4).expect("fixture menor que u32"),
            data: memory.as_mut_ptr().cast(),
            chunk,
        }
    }
    // Until negotiation completes, only the requested frames become silence.
    #[test]
    fn initializes_pending_output() {
        let ctx = context(Tone, 3);
        ctx.value_format.store(false, Ordering::Release);
        let mut memory = [9.0_f32; 4];
        let mut c = chunk();
        let mut d = project_data(&mut memory, &mut c);
        assert_eq!(execute(&ctx, &mut d, 2, 1), (true, 2));
        assert_eq!(memory, [0.0, 0.0, 9.0, 9.0]);
        assert_eq!(ctx.processed_items.load(Ordering::Acquire), 0);
    }

    #[test]
    fn mono_buffer_respects_requested_capacity_and_budget() {
        let ctx = context(Tone, 3);
        let mut memory = [9.0_f32; 5];
        let mut c = chunk();
        let mut d = project_data(&mut memory, &mut c);
        assert_eq!(execute(&ctx, &mut d, 2, 1), (true, 2));
        assert_eq!(memory, [0.75, 0.75, 9.0, 9.0, 9.0]);
        assert_eq!((c.offset, c.size, c.stride, c.flags), (0, 8, 4, 0));
        assert_eq!(execute(&ctx, &mut d, 0, 1), (true, 3));
        assert_eq!(execute(&ctx, &mut d, u64::MAX, 1), (true, 3));
        assert_eq!(ctx.processed_items.load(Ordering::Acquire), 3);
    }
    struct Alternated;
    impl ProcessAudio for Alternated {
        fn channels(&self) -> u8 {
            2
        }
        fn execute_processing(&mut self, output_result: &mut [f32]) {
            for frame_state in output_result.as_chunks_mut::<2>().0 {
                frame_state[0] = 0.25;
                frame_state[1] = -0.5;
            }
        }
    }
    #[test]
    fn rejects_processor_with_mismatched_dimensions() {
        let mono = ConfigurationOutput::new(48_000, 128, 128).expect("mono");
        let stereo = ConfigurationOutput::stereo(48_000, 128, 128).expect("estéreo");
        assert!(check_processor(mono, &Tone).is_ok());
        assert!(check_processor(stereo, &Alternated).is_ok());
        assert!(matches!(
            check_processor(stereo, &Tone),
            Err(ErrorStream::Configuration)
        ));
        assert!(matches!(
            check_processor(mono, &Alternated),
            Err(ErrorStream::Configuration)
        ));
    }
    #[test]
    fn interleaved_stereo_buffer_preserves_frames_and_canaries() {
        let mut ctx = context(Alternated, 3);
        ctx.channels = 2;
        let mut memory = [9.0_f32; 9];
        let mut c = chunk();
        let mut d = project_data(&mut memory[1..8], &mut c);
        assert_eq!(execute(&ctx, &mut d, 2, 1), (true, 2));
        assert_eq!(memory, [9.0, 0.25, -0.5, 0.25, -0.5, 9.0, 9.0, 9.0, 9.0]);
        assert_eq!((c.offset, c.size, c.stride, c.flags), (0, 16, 8, 0));
        assert_eq!(execute(&ctx, &mut d, 0, 1), (true, 3));
        assert_eq!(memory, [9.0, 0.25, -0.5, 0.25, -0.5, 0.25, -0.5, 9.0, 9.0]);
        assert_eq!((c.size, c.stride), (24, 8));
        d.maxsize = 7;
        let previous = memory;
        let chunk_previous = (c.offset, c.size, c.stride, c.flags);
        let processed_items = ctx.processed_items.load(Ordering::Acquire);
        assert!(!execute(&ctx, &mut d, 1, 1).0);
        assert_eq!(memory, previous);
        assert_eq!((c.offset, c.size, c.stride, c.flags), chunk_previous);
        assert_eq!(ctx.processed_items.load(Ordering::Acquire), processed_items);
    }
    #[test]
    fn caps_at_8192_even_when_buffer_is_larger() {
        let ctx = context(Tone, 8192);
        let mut memory = vec![9.0_f32; 9000];
        let mut c = chunk();
        let mut d = project_data(&mut memory, &mut c);
        assert_eq!(execute(&ctx, &mut d, 9000, 1), (true, 8192));
        assert!(
            memory[..8192]
                .iter()
                .all(|demonstration| demonstration.to_bits() == 0.75_f32.to_bits())
        );
        assert!(
            memory[8192..]
                .iter()
                .all(|demonstration| demonstration.to_bits() == 9.0_f32.to_bits())
        );
        assert_eq!(c.size, 8192 * 4);
    }
    #[test]
    fn rejects_buffer_without_spa() {
        let ctx = context(Tone, 8);
        let mut b = BufferPw {
            buffer: ptr::null_mut(),
            user_data: ptr::null_mut(),
            size: 0,
            requested: 0,
            time: 0,
        };
        // SAFETY: buffer is initialized and the test holds the exclusive guard.
        assert!(!unsafe { populate(&ctx, &raw mut b) });
    }
    #[test]
    fn invalid_buffer_does_not_touch_samples_or_call_processor() {
        let ctx = context(Tone, 8192);
        let mut memory = [9.0_f32; 4];
        let mut c = chunk();
        let mut d = project_data(&mut memory, &mut c);
        assert!(!execute(&ctx, &mut d, 0, 2).0);
        d.flags = 0;
        assert!(!execute(&ctx, &mut d, 0, 1).0);
        d.flags = 2;
        d.data = ptr::null_mut();
        assert!(!execute(&ctx, &mut d, 0, 1).0);
        d.data = memory.as_mut_ptr().cast::<u8>().wrapping_add(1).cast();
        assert!(!execute(&ctx, &mut d, 0, 1).0);
        d.data = memory.as_mut_ptr().cast();
        d.chunk = ptr::null_mut();
        assert!(!execute(&ctx, &mut d, 0, 1).0);
        d.chunk = &raw mut c;
        d.maxsize = 0;
        assert!(!execute(&ctx, &mut d, 0, 1).0);
        assert_eq!(memory, [9.0; 4]);
        assert_eq!(ctx.processed_items.load(Ordering::Acquire), 0);
    }
    struct Payload(std::sync::Arc<AtomicBool>);
    impl Drop for Payload {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }
    struct Fails(std::sync::Arc<AtomicBool>);
    impl ProcessAudio for Fails {
        fn execute_processing(&mut self, _: &mut [f32]) {
            std::panic::panic_any(Payload(self.0.clone()));
        }
    }
    #[test]
    fn panic_is_deferred_until_control_context_is_destroyed() {
        let erased = Arc::new(AtomicBool::new(false));
        let ctx = context(Fails(Arc::clone(&erased)), 16);
        let mut memory = [4.0_f32; 2];
        let mut c = chunk();
        let mut d = project_data(&mut memory, &mut c);
        assert!(execute(&ctx, &mut d, 0, 1).0);
        assert_eq!(memory, [0.0; 2]);
        assert!(ctx.failure.load(Ordering::Acquire));
        assert!(!erased.load(Ordering::Acquire));
        assert!(execute(&ctx, &mut d, 0, 1).0);
        drop(ctx);
        assert!(erased.load(Ordering::Acquire));
    }
    #[test]
    fn reentry_leaves_state_untouched_and_quarantine_is_not_shutdown() {
        let ctx = context(Tone, 16);
        // SAFETY: the guard is already busy; the trampoline exits before accessing C.
        unsafe { execute_processing::<Tone>((&raw const ctx).cast_mut().cast()) };
        assert!(ctx.busy.load(Ordering::Acquire));
        assert_eq!(ctx.processed_items.load(Ordering::Acquire), 0);
        let mut audio_stream: StreamOutput<Tone> = StreamOutput {
            resources: None,
            quarantine: true,
            failure_final: None,
            processed_final: 0,
            delivered_final: 0,
        };
        assert_eq!(audio_stream.current_status(), StateOutput::Error);
        assert!(matches!(audio_stream.shut(), Err(ErrorStream::Obstacle)));
        assert!(matches!(audio_stream.shut(), Err(ErrorStream::Obstacle)));
    }
}
