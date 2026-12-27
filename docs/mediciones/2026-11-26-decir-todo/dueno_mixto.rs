//! Isolated probe: clause extraction before and after PCM synthesis.

#[cfg(target_os = "linux")]
mod linux {
    use std::error::Error;
    use std::ffi::{CStr, CString};
    use std::ops::ControlFlow;
    use std::sync::atomic::AtomicBool;

    use ffi_espeak::{MotorEspeak, PreparacionEspeak, ResultadoSintesis};
    use infraestructura_voz::piper::adaptar_clausula_espeak;

    type Resultado<T> = Result<T, Box<dyn Error>>;
    type Clausula = (String, i32, String, bool);

    fn extraer(motor: &mut MotorEspeak, texto: &CStr) -> Resultado<Vec<Clausula>> {
        let mut area = [0; 16_384];
        let mut clausulas = Vec::new();
        let resultado = motor.fonemizar_clausulas(
            texto,
            &mut area,
            || true,
            |clausula| match adaptar_clausula_espeak(clausula.ipa, clausula.terminador) {
                Ok(adaptada) => {
                    clausulas.push((
                        clausula.ipa.to_owned(),
                        clausula.terminador,
                        adaptada.fonemas,
                        adaptada.fin_oracion,
                    ));
                    ControlFlow::Continue(())
                }
                Err(error) => ControlFlow::Break(error),
            },
        )?;
        if let ControlFlow::Break(error) = resultado {
            return Err(error.into());
        }
        Ok(clausulas)
    }

    fn pcm(motor: &mut MotorEspeak, texto: &CStr) -> Resultado<()> {
        let mut muestras = 0_usize;
        let mut con_senal = 0_usize;
        let estado = motor.sintetizar(
            texto,
            |bloque| {
                muestras += bloque.len();
                con_senal += bloque.iter().filter(|muestra| **muestra != 0).count();
                true
            },
            &AtomicBool::new(false),
        )?;
        if estado != ResultadoSintesis::Terminada || con_senal == 0 {
            return Err("síntesis sin señal o incompleta".into());
        }
        println!("pcm {texto:?}: {muestras} muestras, {con_senal} no nulas");
        Ok(())
    }

    pub fn ejecutar() -> Resultado<()> {
        let mut motor = PreparacionEspeak::nueva()?.adoptar();
        let frase = CString::new("Hola, ¿cómo estás? Bien.")?;
        let base = extraer(&mut motor, &frase)?;
        if base.len() < 3 || !base.iter().any(|clausula| clausula.3) {
            return Err("faltan cláusulas o fin de oración".into());
        }
        for texto in ["foco", "eco", "foco", "eco"] {
            pcm(&mut motor, &CString::new(texto)?)?;
            if extraer(&mut motor, &frase)? != base {
                return Err("las cláusulas cambiaron tras la síntesis".into());
            }
        }
        for (ipa, terminador, adaptada, fin) in base {
            println!("ipa={ipa:?} terminador={terminador:#010x} piper={adaptada:?} fin={fin}");
        }
        Ok(())
    }
}

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::ejecutar()
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("Esta sonda requiere Linux y eSpeak NG con terminadores.");
}
