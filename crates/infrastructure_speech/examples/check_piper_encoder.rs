//! Checks the Daniela split with the phonemes of "ar" and the official ONNX Runtime.

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "check_piper_encoder/audio_stream.rs"]
mod audio_stream;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "support/piper_model.rs"]
mod model;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "support/regular_file.rs"]
mod regular_file;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "check_piper_encoder/overlap.rs"]
mod overlap;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "check_piper_encoder/speed.rs"]
mod speed;

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod probe {
    use std::error::Error;
    use std::ffi::OsStr;
    use std::num::{NonZeroU8, NonZeroUsize};
    use std::path::Path;

    use super::model::ModelProbe;

    use ffi_onnxruntime::{ErrorOnnx, OutputTensorOnnx, PolicyMemoryOrt, RuntimeOnnx, SessionOnnx};
    use infrastructure_speech::piper::{
        AreaEncodingPiper, ConfigurationPiper, DecoderPiper, EncoderPiper, ErrorEncoderPiper,
        ErrorEncodingPiper, LatentPiper, warm_daniela,
    };

    const PHONEMES: &str = "ˈaɾ ˈaɾ ˈaɾ ˈaɾ";

    const USE: &str = concat!(
        "uso: comprobar_codificador_piper /ruta/a/libonnxruntime voz.json codificador decodificador ",
        "[normal|grandes|bloqueada|grandes-bloqueadas]"
    );

    pub(super) fn inspect_state() -> Result<(), Box<dyn Error>> {
        let call_arguments: Vec<_> = std::env::args_os().skip(1).take(6).collect();
        let [library, json, serializer, message_decoder, options @ ..] = call_arguments.as_slice()
        else {
            return Err(USE.into());
        };
        let policy = match options {
            [] => PolicyMemoryOrt::Normal,
            [input_value] => read_policy(input_value)?,
            _ => return Err(USE.into()),
        };
        let configuration = super::speed::without_noise(&super::regular_file::read(json)?)?;
        let serializer = ModelProbe::open_resource(Path::new(serializer), policy)?;
        let message_decoder = ModelProbe::open_resource(Path::new(message_decoder), policy)?;
        let runtime = RuntimeOnnx::load_data(Path::new(library))?;
        check_models(&runtime, &configuration, &serializer, &message_decoder)
    }

    fn read_policy(spoken_text: &OsStr) -> Result<PolicyMemoryOrt, &'static str> {
        match spoken_text.to_str() {
            Some("normal") => Ok(PolicyMemoryOrt::Normal),
            Some("grandes") => Ok(PolicyMemoryOrt::PagesLarge),
            Some("bloqueada") => Ok(PolicyMemoryOrt::Blocked),
            Some("grandes-bloqueadas") => Ok(PolicyMemoryOrt::PagesLargeBlocked),
            _ => Err(USE),
        }
    }

    fn check_models(
        runtime: &RuntimeOnnx,
        configuration: &ConfigurationPiper,
        model_encoder: &ModelProbe,
        model_decoder: &ModelProbe,
    ) -> Result<(), Box<dyn Error>> {
        let environment = runtime.create_environment(NonZeroU8::MIN.saturating_add(1))?;
        let serializer =
            EncoderPiper::from_session(model_encoder.session(&environment)?, configuration)?;
        let reference = model_decoder.session(&environment)?;
        let message_decoder = DecoderPiper::from_session_daniela(
            model_decoder.session(&environment)?,
            super::overlap::MARGIN,
        )?;
        test_sessions(&serializer, &reference, &message_decoder, configuration)
    }

    fn test_sessions(
        serializer: &EncoderPiper<'_>,
        reference: &SessionOnnx<'_>,
        message_decoder: &DecoderPiper<'_>,
        configuration: &ConfigurationPiper,
    ) -> Result<(), Box<dyn Error>> {
        check_area_insufficient(serializer);
        let mut ids = [0; 64];
        let mut area = AreaEncodingPiper::new_instance(&mut ids);
        let greatest = NonZeroUsize::MIN.saturating_add(95);
        let mut space_latent = vec![0.0; message_decoder.capacity_area(greatest)?];
        warm_daniela(serializer, message_decoder, &mut area, &mut space_latent)?;
        println!("Piper Daniela: calentamiento con PCM finito y señal");
        let latent = serializer.serialize(PHONEMES, &mut area)?;
        check_latent(&latent)?;
        check_audio(
            reference,
            message_decoder,
            &latent,
            configuration,
            &mut space_latent,
        )?;
        drop(latent);
        super::speed::inspect_state(serializer, PHONEMES, &mut area)?;
        Ok(())
    }

    fn check_area_insufficient(serializer: &EncoderPiper<'_>) {
        let mut brief = [0; 1];
        let mut area_brief = AreaEncodingPiper::new_instance(&mut brief);
        assert!(matches!(
            serializer.serialize(PHONEMES, &mut area_brief),
            Err(ErrorEncoderPiper::Phonemes(
                ErrorEncodingPiper::DestinationInsufficient { .. }
            ))
        ));
    }

    fn check_latent(latent: &LatentPiper<'_>) -> Result<(), ErrorEncoderPiper> {
        let form = latent.form();
        let view = latent.view()?;
        assert_eq!(form.channels, 192);
        assert_eq!(view.project_data.len(), form.channels * form.pictures);
        assert!(
            view.project_data
                .iter()
                .all(|demonstration| demonstration.is_finite())
        );
        println!(
            "Piper Daniela {PHONEMES}: latente de {} canales y {} cuadros",
            form.channels, form.pictures,
        );
        Ok(())
    }

    fn check_audio(
        reference: &SessionOnnx<'_>,
        message_decoder: &DecoderPiper<'_>,
        latent: &LatentPiper<'_>,
        configuration: &ConfigurationPiper,
        space_latent: &mut [f32],
    ) -> Result<(), Box<dyn Error>> {
        let audio = audio_complete(reference, latent)?;
        let view = audio.view_f32()?;
        assert!(matches!(view.form, [1, 1, 1, samples] if *samples > 0));
        assert!(
            view.project_data
                .iter()
                .all(|demonstration| demonstration.is_finite())
        );
        assert!(
            view.project_data
                .iter()
                .any(|demonstration| *demonstration != 0.0)
        );
        let quantity = view.project_data.len();
        println!("Piper Daniela: {quantity} muestras finitas tras recuperar Run");
        super::overlap::inspect_state(
            message_decoder,
            latent,
            view.project_data,
            configuration,
            space_latent,
        )?;
        Ok(())
    }

    fn audio_complete<'project_data>(
        message_decoder: &'project_data SessionOnnx<'_>,
        latent: &'project_data LatentPiper<'_>,
    ) -> Result<OutputTensorOnnx<'project_data, 1>, ErrorOnnx> {
        let rejection =
            message_decoder.execute([(c"entrada_inexistente", latent.as_input())], c"output");
        assert!(matches!(
            rejection,
            Err(ErrorOnnx::Operation {
                operation: "Run",
                ..
            })
        ));
        message_decoder.execute([(c"z", latent.as_input())], c"output")
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    probe::inspect_state()
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn main() {
    std::process::exit(2);
}
