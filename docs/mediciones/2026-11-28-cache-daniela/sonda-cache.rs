//! Temporary f12.029 probe. Not part of the repository.
//!
//! Uso:
//!   timeout 180s cargo run -p infraestructura_voz --release --example blindtext-sonda-cache -- \
//!     ORT JSON ENCODER DECODER PAQUETE DIRECTORIO TONO VELOCIDAD DURACION [espera-cache]
//!
//! `espera-cache` enables the repetition assertions expected after integrating the cache; without
//! it the probe only reports results and keeps pre-cache compatibility.

use std::error::Error;
use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use aplicacion::MotorVoz;
use dominio::{DuracionDaniela, Prioridad, TonoDaniela, VelocidadDaniela};
use ffi_espeak::PreparacionEspeak;
use infraestructura_voz::MotorLector;
use infraestructura_voz::motor_lector::tomar_inicio_orden;
use infraestructura_voz::piper_motor::{ModelosDaniela, Piper};

const CORTA_A: &str = "Ventana abierta.";
const CORTA_B: &str = "Menú principal.";
const CORTA_C: &str = "Tres elementos.";
const LARGA: &str = "Esta lectura larga debe ser cortada mientras el modelo todavía trabaja. \
La frase continúa con suficientes palabras para mantener una orden en vuelo y comprobar que \
ningún cuadro viejo llega después del corte.";
const LIMITE: Duration = Duration::from_secs(30);

#[derive(Debug)]
struct Audio {
    orden: u64,
    muestras: Vec<f32>,
}

fn recoger(
    motor: &mut MotorLector,
    identidad: &'static str,
    inicio: Instant,
) -> Result<Audio, Box<dyn Error>> {
    let vence = Instant::now() + LIMITE;
    let mut salida = Vec::new();
    let mut bloque = [0.0_f32; 1024];
    let mut primer_pcm_ms = None;
    let mut id_publicado = None;
    loop {
        if Instant::now() >= vence {
            return Err(format!("plazo de PCM agotado: {identidad}").into());
        }
        let trozo = motor.sintetizar_por_orden(&mut bloque)?;
        if trozo.muestras > bloque.len() {
            return Err("longitud de bloque inválida".into());
        }
        if trozo.muestras > 0 && primer_pcm_ms.is_none() {
            primer_pcm_ms = Some(inicio.elapsed().as_secs_f64() * 1000.0);
        }
        if let Some(id) = tomar_inicio_orden(motor) {
            if id_publicado.replace(id).is_some() {
                return Err("dos marcadores para una orden".into());
            }
        }
        salida.extend_from_slice(&bloque[..trozo.muestras]);
        if trozo.terminado {
            break;
        }
        if trozo.muestras == 0 {
            thread::park_timeout(Duration::from_millis(1));
        }
    }
    if salida.is_empty()
        || !salida.iter().all(|m| m.is_finite())
        || !salida.iter().any(|m| *m != 0.0)
    {
        return Err(format!("PCM vacío, no finito o silencioso: {identidad}").into());
    }
    let orden = motor.ultima_orden();
    if id_publicado != Some(orden) {
        return Err(format!("orden esperada {orden}, marcador {id_publicado:?}").into());
    }
    println!(
        "audio identidad={identidad} orden_id={orden} primer_pcm_ms={} muestras={}",
        primer_pcm_ms.map_or_else(|| "null".to_owned(), |v| format!("{v:.3}")),
        salida.len()
    );
    Ok(Audio {
        orden,
        muestras: salida,
    })
}

fn hablar(
    motor: &mut MotorLector,
    identidad: &'static str,
    texto: &str,
) -> Result<Audio, Box<dyn Error>> {
    let inicio = Instant::now();
    motor.iniciar(texto, Prioridad::Encolar)?;
    recoger(motor, identidad, inicio)
}

fn bits_iguales(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits())
}

fn cortar_larga(motor: &mut MotorLector) -> Result<(), Box<dyn Error>> {
    motor.iniciar(LARGA, Prioridad::Encolar)?;
    let vence = Instant::now() + LIMITE;
    let mut bloque = [0.0_f32; 1];
    loop {
        if Instant::now() >= vence {
            return Err("plazo de inicio de orden larga agotado".into());
        }
        let trozo = motor.sintetizar_por_orden(&mut bloque)?;
        if trozo.muestras > 0 {
            if tomar_inicio_orden(motor) != Some(motor.ultima_orden()) {
                return Err("marcador de la orden a cortar incorrecto".into());
            }
            motor.cancelar()?;
            println!(
                "corte orden_id={} tras_primer_pcm=true",
                motor.ultima_orden()
            );
            return Ok(());
        }
        if trozo.terminado {
            return Err("orden larga terminó sin PCM antes del corte".into());
        }
        thread::park_timeout(Duration::from_millis(1));
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if !(9..=10).contains(&args.len()) {
        return Err("uso: ORT JSON ENCODER DECODER PAQUETE DIRECTORIO TONO VELOCIDAD DURACION [espera-cache]".into());
    }
    fs::create_dir_all(&args[5])?;
    let porcentaje: u8 = args[6].to_str().ok_or("tono inválido")?.parse()?;
    let velocidad: u16 = args[7].to_str().ok_or("velocidad inválida")?.parse()?;
    let duracion: u8 = args[8].to_str().ok_or("duración inválida")?.parse()?;
    let espera_cache = args
        .get(9)
        .and_then(|v| v.to_str())
        .is_some_and(|v| v == "espera-cache");
    println!("espera_cache={espera_cache}");

    let modelos = ModelosDaniela {
        biblioteca: args[0].clone(),
        json: args[1].clone(),
        codificador: args[2].clone(),
        decodificador: args[3].clone(),
        hilos: 2,
        tono: TonoDaniela::nuevo(porcentaje).ok_or("tono inválido")?,
        velocidad: VelocidadDaniela::nuevo(velocidad).ok_or("velocidad inválida")?,
        duracion: DuracionDaniela::nuevo(duracion).ok_or("duración inválida")?,
    };
    let preparacion = PreparacionEspeak::nueva_con_trozo(60)?;
    let piper = Piper::crear_con_respaldo_y_paquete(preparacion, modelos, Some(args[4].clone()))
        .map_err(|(error, _)| error)?;
    let mut motor = MotorLector::Daniela(piper);
    motor.registrar_consumidor(thread::current())?;
    println!("frecuencia_hz={}", motor.frecuencia());

    let bases = [
        hablar(&mut motor, "corta-a-base", CORTA_A)?,
        hablar(&mut motor, "corta-b-base", CORTA_B)?,
        hablar(&mut motor, "corta-c-base", CORTA_C)?,
    ];
    for vuelta in 1..=4 {
        for (indice, (identidad, texto)) in [
            ("corta-a", CORTA_A),
            ("corta-b", CORTA_B),
            ("corta-c", CORTA_C),
        ]
        .into_iter()
        .enumerate()
        {
            let audio = hablar(&mut motor, identidad, texto)?;
            let igual = bits_iguales(&bases[indice].muestras, &audio.muestras);
            println!("coincide identidad={identidad} vuelta={vuelta} bits_iguales={igual}");
            if espera_cache && !igual {
                return Err(format!("la repetición {identidad} no coincide bit a bit").into());
            }
            if audio.orden <= bases[indice].orden {
                return Err("una repetición reutilizó la identidad anterior".into());
            }
        }
    }
    cortar_larga(&mut motor)?;
    let tras_corte = hablar(&mut motor, "corta-a-tras-corte", CORTA_A)?;
    let igual = bits_iguales(&bases[0].muestras, &tras_corte.muestras);
    println!("coincide replay_actual={igual}");
    if espera_cache && !igual {
        return Err("el replay tras corte no coincide con la frase actual".into());
    }
    Ok(())
}
