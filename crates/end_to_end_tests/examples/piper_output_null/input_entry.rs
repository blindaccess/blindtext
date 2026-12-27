//! Probe entry. The text is processed on the owner of the process's eSpeak engine.

use std::borrow::Cow;
use std::error::Error;
use std::ffi::{CStr, CString, OsStr, OsString};
use std::ops::ControlFlow;
use std::path::PathBuf;

use ffi_espeak::PreparationEspeak;
use infrastructure_speech::piper::{ConfigurationPiper, adapt_clause_espeak};

const USE: &str = concat!(
    "uso: piper_output_null libonnxruntime.so voz.onnx.json encoder.onnx decoder.onnx ",
    "[una oración en español]"
);
const PHONEMES_FIXED: &str = "sˈi.";
const MAXIMUM_TEXT: usize = 4096;
const AREA_PHONEMES: usize = 16_384;

pub(super) struct Arguments {
    pub(super) library: PathBuf,
    pub(super) json: PathBuf,
    pub(super) serializer: PathBuf,
    pub(super) message_decoder: PathBuf,
    pub(super) spoken_text: Option<OsString>,
}

pub(super) fn call_arguments() -> Result<Arguments, &'static str> {
    let call_arguments: Vec<_> = std::env::args_os().skip(1).take(6).collect();
    let [library, json, serializer, message_decoder, spoken_text @ ..] = call_arguments.as_slice()
    else {
        return Err(USE);
    };
    if spoken_text.len() > 1 {
        return Err(USE);
    }
    Ok(Arguments {
        library: library.into(),
        json: json.into(),
        serializer: serializer.into(),
        message_decoder: message_decoder.into(),
        spoken_text: spoken_text.first().cloned(),
    })
}

pub(super) fn phonemes(
    spoken_text: Option<&OsStr>,
    configuration: &ConfigurationPiper,
) -> Result<Cow<'static, str>, Box<dyn Error>> {
    let Some(spoken_text) = spoken_text else {
        return Ok(Cow::Borrowed(PHONEMES_FIXED));
    };
    let spoken_text = spoken_text.to_str().ok_or("piper.sonda_texto_no_utf8")?;
    if spoken_text.len() > MAXIMUM_TEXT || spoken_text.trim().is_empty() {
        return Err("piper.sonda_tamano_texto_invalido".into());
    }
    if configuration.speech_espeak() != "es-419" {
        return Err("piper.sonda_requiere_espeak_es_419".into());
    }
    phonemize(&CString::new(spoken_text)?).map(Cow::Owned)
}

fn phonemize(spoken_text: &CStr) -> Result<String, Box<dyn Error>> {
    let mut engine = PreparationEspeak::new_instance()?.adopt();
    let mut area = [0; AREA_PHONEMES];
    let mut phrase = String::new();
    let mut end_point = false;
    let outcome = engine.phonemize_clauses(
        spoken_text,
        &mut area,
        || true,
        |clause| {
            let clause = match adapt_clause_espeak(clause.ipa, clause.terminator) {
                Ok(clause) => clause,
                Err(error) => return ControlFlow::Break(Err(error.into())),
            };
            if clause.phonemes.trim().is_empty() {
                return ControlFlow::Continue(());
            }
            if end_point {
                return ControlFlow::Break(Err("piper.sonda_requiere_una_oracion".into()));
            }
            phrase.push_str(&clause.phonemes);
            end_point = clause.end_sentence;
            ControlFlow::Continue(())
        },
    )?;
    if let ControlFlow::Break(error) = outcome {
        return error;
    }
    if phrase.is_empty() {
        return Err("piper.sonda_sin_fonemas".into());
    }
    Ok(phrase)
}
