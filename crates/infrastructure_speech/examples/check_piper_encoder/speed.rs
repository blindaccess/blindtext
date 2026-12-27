use ffi_onnxruntime::ErrorOnnx;

use infrastructure_speech::piper::{
    AreaEncodingPiper, ConfigurationPiper, EncoderPiper, ErrorEncoderPiper, FactorSpeedPiper,
};

pub(super) fn without_noise(
    bytes: &[u8],
) -> Result<ConfigurationPiper, Box<dyn std::error::Error>> {
    let mut document_value: serde_json::Value = serde_json::from_slice(bytes)?;
    let inference = document_value
        .as_object_mut()
        .ok_or("la configuración debe ser un objeto")?
        .entry("inference")
        .or_insert_with(|| serde_json::json!({}));
    let scales = inference
        .as_object_mut()
        .ok_or("las escalas deben ser un objeto")?;
    scales.insert("noise_scale".into(), 0.into());
    scales.insert("noise_w".into(), 0.into());
    Ok(ConfigurationPiper::desde_json(&serde_json::to_vec(
        &document_value,
    )?)?)
}

pub(super) fn inspect_state(
    serializer: &EncoderPiper<'_>,
    phonemes: &str,
    area: &mut AreaEncodingPiper<'_>,
) -> Result<(), ErrorEncoderPiper> {
    check_cutoff(serializer, phonemes, area)?;
    let normal = serializer.serialize(phonemes, area)?.form().pictures;
    let explicit_choice = serializer
        .encode_with_speed(phonemes, FactorSpeedPiper::NORMAL, area)?
        .form()
        .pictures;
    let sluggish_response = serializer
        .encode_with_speed(phonemes, FactorSpeedPiper::new_item(0.5)?, area)?
        .form()
        .pictures;
    let quick = serializer
        .encode_with_speed(phonemes, FactorSpeedPiper::new_item(2.0)?, area)?
        .form()
        .pictures;
    assert_eq!(normal, explicit_choice);
    assert!(sluggish_response > normal && quick < normal);
    println!("Piper Daniela: 0,5×={sluggish_response} 1×={normal} 2×={quick} cuadros");
    Ok(())
}

fn check_cutoff(
    serializer: &EncoderPiper<'_>,
    phonemes: &str,
    area: &mut AreaEncodingPiper<'_>,
) -> Result<(), ErrorEncoderPiper> {
    let (mut first_entry, mut cutoff) = serializer.prepare_order()?;
    cutoff.cancel()?;
    let outcome = first_entry.serialize(phonemes, FactorSpeedPiper::NORMAL, area);
    assert!(matches!(
        outcome,
        Err(ErrorEncoderPiper::Onnx(ErrorOnnx::Operation {
            operation: "Run",
            ..
        }))
    ));
    drop(outcome);
    let (mut new_instance, _command_new) = serializer.prepare_order()?;
    let latent = new_instance.serialize(phonemes, FactorSpeedPiper::NORMAL, area)?;
    assert!(latent.form().pictures > 0);
    println!("Piper Daniela: corte del codificador y orden nueva comprobados");
    Ok(())
}
