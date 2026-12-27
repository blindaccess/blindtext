//! Native test of the Daniela engine: full phrase without gaps and a cut in the middle of the
//! phrase.
//!
//! Needs ONNX Runtime 1.31.1 and the Daniela High voice installed. The paths come from
//! `BLINDTEXT_ORT` (the .so library) and `BLINDTEXT_VOZ` (the voice folder); without those
//! variables the ones of the test VM are used. It is marked ignored because the gates do not carry
//! those artifacts; if they are missing, the test ends without doing anything so as not to break
//! the gate of whoever lacks them. ONNX Runtime's telemetry is turned off by the environment itself
//! on creation, so no variable is needed in the environment.
#![forbid(unsafe_code)]

#[cfg(target_os = "linux")]
mod linux {
    use std::path::PathBuf;

    use aplicacion::MotorVoz;
    use infraestructura_voz::piper_motor::{ModelosDaniela, Piper};

    /// Daniela's frequency, for measuring durations.
    const FRECUENCIA: usize = 22_050;
    /// The longest silence allowed inside the phrase, in samples (300 ms).
    const HUECO_MAXIMO: usize = FRECUENCIA * 3 / 10;
    /// What is synthesized: two sentences with a comma.
    const FRASE: &str =
        "La ventana está abierta, el correo llegó esta mañana. Los documentos están listos.";

    fn modelos() -> Option<ModelosDaniela> {
        let biblioteca = std::env::var_os("BLINDTEXT_ORT").map_or_else(
            || PathBuf::from(format!("{}/ort-1.31.1/libonnxruntime.so.1.31.1", hogar())),
            PathBuf::from,
        );
        let voz = std::env::var_os("BLINDTEXT_VOZ").map_or_else(
            || {
                PathBuf::from(format!(
                    "{}/.local/share/blindtext/voces/es_AR-daniela-high",
                    hogar()
                ))
            },
            PathBuf::from,
        );
        if !biblioteca.exists() || !voz.join("transmision").exists() {
            return None;
        }
        Some(ModelosDaniela {
            biblioteca,
            json: voz.join("es_AR-daniela-high.onnx.json"),
            codificador: voz.join("transmision/es_AR-daniela-high.encoder.onnx"),
            decodificador: voz.join("transmision/es_AR-daniela-high.decoder.onnx"),
            hilos: 2,
        })
    }

    fn hogar() -> String {
        std::env::var("HOME").unwrap_or_else(|_| "/home/blindtext".to_owned())
    }

    /// Drains the engine until the phrase ends or the deadline runs out; returns the PCM.
    fn drenar(motor: &mut Piper, tope: usize) -> Vec<f32> {
        let mut pcm = Vec::new();
        let mut bloque = [0.0_f32; 4096];
        let limite = std::time::Instant::now() + std::time::Duration::from_secs(120);
        while pcm.len() < tope && std::time::Instant::now() < limite {
            match motor.sintetizar(&mut bloque) {
                Ok(trozo) => {
                    pcm.extend_from_slice(&bloque[..trozo.muestras]);
                    if trozo.terminado && trozo.muestras == 0 && !pcm.is_empty() {
                        break;
                    }
                    if trozo.muestras == 0 {
                        std::thread::sleep(std::time::Duration::from_millis(2));
                    }
                }
                Err(_) => break,
            }
        }
        pcm
    }

    /// The longest silence in the PCM, in samples, with a -50 dBFS threshold over 5 ms windows.
    #[allow(clippy::cast_precision_loss)] // la ventana es chica: 110 muestras
    fn hueco_mas_largo(pcm: &[f32]) -> usize {
        let ventana = FRECUENCIA / 200;
        let umbral = 10.0_f32.powf(-50.0 / 20.0);
        let mut mayor = 0;
        let mut actual = 0;
        for trozo in pcm.chunks(ventana) {
            let energia = trozo.iter().map(|m| m * m).sum::<f32>() / trozo.len().max(1) as f32;
            if energia.sqrt() < umbral {
                actual += trozo.len();
            } else {
                mayor = mayor.max(actual);
                actual = 0;
            }
        }
        mayor.max(actual)
    }

    #[test]
    fn sintetiza_una_frase_completa_sin_huecos() {
        let Some(modelos) = modelos() else {
            return;
        };
        let Ok(preparacion) = ffi_espeak::PreparacionEspeak::nueva_con_trozo(60) else {
            return;
        };
        let mut motor = match Piper::crear(preparacion, modelos) {
            Ok(motor) => motor,
            Err(error) => panic!("no se pudo crear el motor: {error:?}"),
        };
        assert_eq!(motor.frecuencia(), 22_050);
        motor
            .iniciar(FRASE, dominio::Prioridad::Encolar)
            .expect("iniciar");
        let pcm = drenar(&mut motor, FRECUENCIA * 12);
        assert!(
            pcm.len() > FRECUENCIA,
            "la frase sonó {} muestras",
            pcm.len()
        );
        let hueco = hueco_mas_largo(&pcm);
        assert!(
            hueco <= HUECO_MAXIMO,
            "hueco de {hueco} muestras en la frase"
        );
    }

    #[test]
    fn el_corte_para_el_audio_a_mitad_de_frase() {
        let Some(modelos) = modelos() else {
            return;
        };
        let Ok(preparacion) = ffi_espeak::PreparacionEspeak::nueva_con_trozo(60) else {
            return;
        };
        let mut motor = match Piper::crear(preparacion, modelos) {
            Ok(motor) => motor,
            Err(error) => panic!("no se pudo crear el motor: {error:?}"),
        };
        let larga = format!("{FRASE} {FRASE} {FRASE} {FRASE} {FRASE} {FRASE}");
        motor
            .iniciar(&larga, dominio::Prioridad::Encolar)
            .expect("iniciar");
        let antes = drenar(&mut motor, FRECUENCIA / 2);
        assert!(!antes.is_empty(), "no hubo audio antes del corte");
        motor.cancelar().expect("cancelar");
        std::thread::sleep(std::time::Duration::from_millis(50));
        let despues = drenar(&mut motor, FRECUENCIA * 4);
        assert!(
            despues.len() < FRECUENCIA * 2,
            "después del corte sonaron {} muestras",
            despues.len()
        );
    }

    #[test]
    fn ipa_externo_reutiliza_el_dueño_de_espeak_y_conserva_el_pcm() {
        use std::ffi::CString;
        use std::ops::ControlFlow;
        use std::sync::atomic::AtomicBool;

        use ffi_espeak::{PreparacionEspeak, ResultadoSintesis};
        use infraestructura_voz::piper::adaptar_clausula_espeak;

        let frase = "Sí.";
        let pcm = if std::env::var_os("BLINDTEXT_IPA_EXTERNO").is_some() {
            let c = CString::new(frase).unwrap();
            let mut espeak = PreparacionEspeak::nueva_con_trozo(60).unwrap().adoptar();
            let mut piper = Piper::crear_para_ipa(modelos().unwrap()).unwrap();
            let mut ipa = String::new();
            let resultado = espeak
                .fonemizar_clausulas(
                    &c,
                    &mut [0; 16_384],
                    || true,
                    |clausula| {
                        let adaptada =
                            adaptar_clausula_espeak(clausula.ipa, clausula.terminador).unwrap();
                        ipa.push_str(&adaptada.fonemas);
                        ControlFlow::<()>::Continue(())
                    },
                )
                .unwrap();
            assert_eq!(resultado, ControlFlow::Continue(()));
            assert!(!ipa.is_empty());

            piper
                .iniciar_ipa_adaptado(&ipa, dominio::Prioridad::Encolar)
                .unwrap();
            let mut con_senal = 0;
            let estado = espeak
                .sintetizar(
                    &c,
                    |bloque| {
                        con_senal += bloque.iter().filter(|&&muestra| muestra != 0).count();
                        true
                    },
                    &AtomicBool::new(false),
                )
                .unwrap();
            assert_eq!(estado, ResultadoSintesis::Terminada);
            assert!(con_senal > 0);
            let pcm = drenar(&mut piper, FRECUENCIA * 5);
            assert!(!pcm.is_empty());
            eprintln!("eSpeak conservó el dueño y produjo {con_senal} muestras no nulas.");
            pcm
        } else {
            let preparacion = PreparacionEspeak::nueva_con_trozo(60).unwrap();
            let mut piper = Piper::crear(preparacion, modelos().unwrap()).unwrap();
            piper.iniciar(frase, dominio::Prioridad::Encolar).unwrap();
            drenar(&mut piper, FRECUENCIA * 5)
        };
        assert!(!pcm.is_empty() && pcm.iter().any(|muestra| *muestra != 0.0));
        let crudo: Vec<u8> = pcm
            .iter()
            .flat_map(|muestra| muestra.to_le_bytes())
            .collect();
        std::fs::write(std::env::var_os("BLINDTEXT_PCM_PRUEBA").unwrap(), crudo).unwrap();
        eprintln!("PCM: {} muestras.", pcm.len());
    }
}
