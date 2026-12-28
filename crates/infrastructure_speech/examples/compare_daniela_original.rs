//! Compares the PCM of Daniela's original ONNX with the complete split decoder.

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "support/regular_file.rs"]
mod regular_file;

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod probe {
    use std::error::Error;
    use std::ffi::CStr;
    use std::num::NonZeroU8;
    use std::path::Path;

    use ffi_onnxruntime::{
        DataTensorOnnx, ErrorOnnx, OutputTensorOnnx, RuntimeOnnx, SessionOnnx, ThreadsSession,
    };
    use infrastructure_speech::piper::ConfigurationPiper;

    type Outcome<T> = Result<T, Box<dyn Error>>;

    fn infer<'a>(
        session: &'a SessionOnnx<'_>,
        ids: &'a mut [i64],
        sequence_length: &'a mut [i64; 1],
        scales: &'a mut [f32; 3],
        output_result: &CStr,
    ) -> Result<OutputTensorOnnx<'a, 3>, ErrorOnnx> {
        let ids = session.tensor(&[1, sequence_length[0]], DataTensorOnnx::Integers(ids))?;
        let sequence_length = session.tensor(&[1], DataTensorOnnx::Integers(sequence_length))?;
        let scales = session.tensor(&[3], DataTensorOnnx::Real(scales))?;
        session.execute(
            [
                (c"input", ids),
                (c"input_lengths", sequence_length),
                (c"scales", scales),
            ],
            output_result,
        )
    }

    fn compare(original: &[f32], split_up: &[f32]) -> Outcome<()> {
        assert_eq!(original.len(), split_up.len());
        assert_ne!(original, [] as [f32; 0]);
        let mut distinct = 0;
        let mut greatest = 0.0_f64;
        let mut squares = 0.0;
        let mut energy = 0.0;
        for (&a, &b) in original.iter().zip(split_up) {
            assert!(a.is_finite() && b.is_finite());
            distinct += usize::from(a.to_bits() != b.to_bits());
            let delta = f64::from(a) - f64::from(b);
            greatest = greatest.max(delta.abs());
            squares += delta * delta;
            energy += f64::from(a).powi(2);
        }
        assert!(energy > 0.0);
        let quantity = f64::from(u32::try_from(original.len())?);
        println!(
            "muestras={} diferencias_bits={distinct} max_abs={greatest:.12e} rmse={:.12e} rms_original={:.12e}",
            original.len(),
            (squares / quantity).sqrt(),
            (energy / quantity).sqrt()
        );
        assert_eq!(distinct, 0, "los PCM f32 difieren");
        Ok(())
    }

    fn test_operation(
        original: &SessionOnnx<'_>,
        serializer: &SessionOnnx<'_>,
        message_decoder: &SessionOnnx<'_>,
        ids: &mut [i64],
    ) -> Outcome<()> {
        let mut sequence_length = [i64::try_from(ids.len())?];
        let mut scales = [0.0, 1.0, 0.0];
        println!("ids={ids:?} escalas={scales:?}");
        let reference = {
            let audio = infer(original, ids, &mut sequence_length, &mut scales, c"output")?;
            let view = audio.view_f32()?;
            assert!(matches!(view.form, [1, 1, 1, n] if *n > 0));
            view.project_data.to_vec()
        };
        let z = infer(serializer, ids, &mut sequence_length, &mut scales, c"z")?;
        let latent = z.view_f32()?;
        assert!(matches!(latent.form, [1, 192, t] if *t > 0));
        assert!(latent.project_data.iter().all(|x| x.is_finite()));
        let audio = message_decoder.execute([(c"z", z.as_input())], c"output")?;
        let view = audio.view_f32()?;
        assert!(matches!(view.form, [1, 1, 1, n] if *n == 256 * latent.form[2]));
        println!("latente={:?} audio={:?}", latent.form, view.form);
        compare(&reference, view.project_data)
    }

    pub(super) fn execute() -> Outcome<()> {
        let args: Vec<_> = std::env::args_os().skip(1).take(6).collect();
        let [lib, json, original, encoder, decoder] = args.as_slice() else {
            return Err(
                "uso: comparar_daniela_original biblioteca JSON original codificador decodificador"
                    .into(),
            );
        };
        let runtime = RuntimeOnnx::load_data(Path::new(lib))?;
        let configuration = ConfigurationPiper::desde_json(&super::regular_file::read(json)?)?;
        let models = [
            super::regular_file::read(original)?,
            super::regular_file::read(encoder)?,
            super::regular_file::read(decoder)?,
        ];
        inspect_state(&runtime, &models, &configuration)
    }

    fn inspect_state(
        runtime: &RuntimeOnnx,
        [original, encoder, decoder]: &[Vec<u8>; 3],
        configuration: &ConfigurationPiper,
    ) -> Outcome<()> {
        let environment = runtime.create_environment(NonZeroU8::MIN.saturating_add(1))?;
        let pool = ThreadsSession::SharedItems;
        let original = environment.create_session(original, pool)?;
        let encoder = environment.create_session(encoder, pool)?;
        let decoder = environment.create_session(decoder, pool)?;
        for phonemes in ["ˈaɾ", "ˈaɾ ˈaɾ ˈaɾ ˈaɾ", "ˈola mˈundo."] {
            let mut ids = [0; 128];
            let quantity = configuration.write_ids(phonemes, &mut ids)?;
            println!("fonemas={phonemes}");
            test_operation(&original, &encoder, &decoder, &mut ids[..quantity])?;
        }
        Ok(())
    }

    #[cfg(test)]
    #[allow(clippy::unwrap_used)]
    mod test_suite {
        #[test]
        #[should_panic(expected = "los PCM f32 difieren")]
        fn detects_difference_in_last_bit() {
            let neighbor = f32::from_bits(1.0_f32.to_bits() + 1);
            super::compare(&[1.0], &[neighbor]).unwrap();
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    probe::execute()
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn main() {
    std::process::exit(2);
}
