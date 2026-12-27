//! Probe entry. The text is processed on the owner of the process's eSpeak engine.

use std::borrow::Cow;
use std::error::Error;
use std::ffi::{CStr, CString, OsStr, OsString};
use std::ops::ControlFlow;
use std::path::PathBuf;

use ffi_espeak::PreparacionEspeak;
use infraestructura_voz::piper::{ConfiguracionPiper, adaptar_clausula_espeak};

const USO: &str = concat!(
    "uso: piper_salida_nula libonnxruntime.so voz.onnx.json encoder.onnx decoder.onnx ",
    "[una oración en español]"
);
const FONEMAS_FIJOS: &str = "sˈi.";
const MAXIMO_TEXTO: usize = 4096;
const AREA_FONEMAS: usize = 16_384;

pub(super) struct Argumentos {
    pub(super) biblioteca: PathBuf,
    pub(super) json: PathBuf,
    pub(super) codificador: PathBuf,
    pub(super) decodificador: PathBuf,
    pub(super) texto: Option<OsString>,
}

pub(super) fn argumentos() -> Result<Argumentos, &'static str> {
    let argumentos: Vec<_> = std::env::args_os().skip(1).take(6).collect();
    let [biblioteca, json, codificador, decodificador, texto @ ..] = argumentos.as_slice() else {
        return Err(USO);
    };
    if texto.len() > 1 {
        return Err(USO);
    }
    Ok(Argumentos {
        biblioteca: biblioteca.into(),
        json: json.into(),
        codificador: codificador.into(),
        decodificador: decodificador.into(),
        texto: texto.first().cloned(),
    })
}

pub(super) fn fonemas(
    texto: Option<&OsStr>,
    configuracion: &ConfiguracionPiper,
) -> Result<Cow<'static, str>, Box<dyn Error>> {
    let Some(texto) = texto else {
        return Ok(Cow::Borrowed(FONEMAS_FIJOS));
    };
    let texto = texto.to_str().ok_or("piper.sonda_texto_no_utf8")?;
    if texto.len() > MAXIMO_TEXTO || texto.trim().is_empty() {
        return Err("piper.sonda_tamano_texto_invalido".into());
    }
    if configuracion.voz_espeak() != "es-419" {
        return Err("piper.sonda_requiere_espeak_es_419".into());
    }
    fonemizar(&CString::new(texto)?).map(Cow::Owned)
}

fn fonemizar(texto: &CStr) -> Result<String, Box<dyn Error>> {
    let mut motor = PreparacionEspeak::nueva()?.adoptar();
    let mut area = [0; AREA_FONEMAS];
    let mut frase = String::new();
    let mut fin = false;
    let resultado = motor.fonemizar_clausulas(
        texto,
        &mut area,
        || true,
        |clausula| {
            let clausula = match adaptar_clausula_espeak(clausula.ipa, clausula.terminador) {
                Ok(clausula) => clausula,
                Err(error) => return ControlFlow::Break(Err(error.into())),
            };
            if clausula.fonemas.trim().is_empty() {
                return ControlFlow::Continue(());
            }
            if fin {
                return ControlFlow::Break(Err("piper.sonda_requiere_una_oracion".into()));
            }
            frase.push_str(&clausula.fonemas);
            fin = clausula.fin_oracion;
            ControlFlow::Continue(())
        },
    )?;
    if let ControlFlow::Break(error) = resultado {
        return error;
    }
    if frase.is_empty() {
        return Err("piper.sonda_sin_fonemas".into());
    }
    Ok(frase)
}
