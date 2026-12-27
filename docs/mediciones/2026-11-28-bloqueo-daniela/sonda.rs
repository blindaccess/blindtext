//! Watches the locked memory while Daniela's worker speaks.

#[cfg(target_os = "linux")]
mod linux {
    use std::error::Error;
    use std::path::PathBuf;
    use std::thread;
    use std::time::{Duration, Instant};

    use aplicacion::MotorVoz;
    use dominio::Prioridad;
    use ffi_espeak::PreparacionEspeak;
    use ffi_onnxruntime::{ErrorMapeoOrt, PoliticaMemoriaOrt};
    use infraestructura_voz::{
        ConfiguracionEspeak, ErrorPiperMotor, Espeak, ModelosDaniela, Piper,
    };

    fn memoria() -> Result<u64, Box<dyn Error>> {
        let estado = std::fs::read_to_string("/proc/self/status")?;
        let linea = estado
            .lines()
            .find(|linea| linea.starts_with("VmLck:"))
            .ok_or("falta VmLck")?;
        Ok(linea
            .split_whitespace()
            .nth(1)
            .ok_or("falta cantidad")?
            .parse()?)
    }

    fn hablar<M: MotorVoz>(motor: &mut M) -> Result<usize, M::Error> {
        let frase = "Hola, el lector comprueba los modelos de Daniela.";
        motor.iniciar(frase, Prioridad::Encolar)?;
        let plazo = Instant::now() + Duration::from_secs(12);
        let mut destino = [0.0_f32; 1024];
        let mut muestras = 0;
        while Instant::now() < plazo {
            let trozo = motor.sintetizar(&mut destino)?;
            assert!(destino[..trozo.muestras].iter().all(|pcm| pcm.is_finite()));
            muestras += destino[..trozo.muestras]
                .iter()
                .filter(|&&pcm| pcm != 0.0)
                .count();
            if trozo.terminado {
                break;
            }
            if trozo.muestras == 0 {
                thread::park_timeout(Duration::from_millis(2));
            }
        }
        assert!(muestras > 1000, "sin PCM con señal");
        Ok(muestras)
    }

    pub fn ejecutar() -> Result<(), Box<dyn Error>> {
        let caso = std::env::args().nth(1).ok_or("falta caso")?;
        let ort = PathBuf::from(std::env::var_os("BLINDTEXT_ORT").ok_or("falta BLINDTEXT_ORT")?);
        let voz = PathBuf::from(std::env::var_os("BLINDTEXT_VOZ").ok_or("falta BLINDTEXT_VOZ")?);
        let modelos = ModelosDaniela {
            biblioteca: ort,
            json: voz.join("es_AR-daniela-high.onnx.json"),
            codificador: voz.join("transmision/es_AR-daniela-high.encoder.onnx"),
            decodificador: voz.join("transmision/es_AR-daniela-high.decoder.onnx"),
            hilos: 2,
        };
        let bytes = std::fs::metadata(&modelos.codificador)?.len()
            + std::fs::metadata(&modelos.decodificador)?.len();
        let antes = memoria()?;
        let politica = if caso == "normal" {
            PoliticaMemoriaOrt::Normal
        } else {
            PoliticaMemoriaOrt::Bloqueada
        };
        let preparacion = PreparacionEspeak::nueva()?;
        match Piper::crear_con_politica_y_paquete(preparacion, modelos, None, politica) {
            Ok(mut motor) => {
                let residente = memoria()?;
                match caso.as_str() {
                    "normal" => assert_eq!(residente, antes),
                    "bloqueada" => assert!(residente >= antes + bytes.div_ceil(1024)),
                    _ => return Err(format!("se esperaba rechazo para {caso}").into()),
                }
                let pcm = hablar(&mut motor)?;
                assert_eq!(memoria()?, residente);
                drop(motor);
                println!(
                    "{caso}: antes={antes} KiB durante={residente} KiB después={} KiB PCM={pcm}",
                    memoria()?
                );
            }
            Err((ErrorPiperMotor::Mapeo(ErrorMapeoOrt::Bloqueo(causa)), respaldo))
                if caso.starts_with("rechazo") =>
            {
                assert_eq!(memoria()?, antes);
                let mut motor = Espeak::crear(*respaldo, ConfiguracionEspeak::default())?;
                let pcm = hablar(&mut motor)?;
                println!(
                    "{caso}: {causa}; antes={antes} KiB después={} KiB PCM eSpeak={pcm}",
                    memoria()?
                );
            }
            Err((error, _)) => return Err(error.into()),
        }
        assert_eq!(memoria()?, antes);
        Ok(())
    }
}

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::ejecutar()
}

#[cfg(not(target_os = "linux"))]
fn main() {}
