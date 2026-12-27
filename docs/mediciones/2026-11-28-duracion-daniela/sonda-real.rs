//! Temporary Linux example for `crates/infraestructura_voz/examples/`. Usage: timeout 180s cargo
//! run -p infraestructura_voz --release --example blindtext-sonda-tono -- ORT JSON ENCODER DECODER
//! PAQUETE DIRECTORIO TONO VELOCIDAD DURACION. Outputs: mono little-endian f32 without a header;
//! frequency printed to stdout.
use std::error::Error;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use aplicacion::MotorVoz;
use dominio::{ClaveClipCaracter, DuracionDaniela, Prioridad, TonoDaniela, VelocidadDaniela};
use ffi_espeak::PreparacionEspeak;
use infraestructura_voz::MotorLector;
use infraestructura_voz::motor_lector::iniciar_eco;
use infraestructura_voz::paquete_daniela::PaqueteDaniela;
use infraestructura_voz::piper_motor::{ModelosDaniela, Piper};

const TEXTO: &str = "La ventana está abierta y el lector anuncia el contenido con claridad.";
const LARGO: &str = "Esta es una lectura larga que será interrumpida antes de terminar. El lector sigue leyendo una frase diferente para comprobar que el corte descarta todos los datos anteriores. La ventana contiene varias opciones y el usuario puede recorrerlas con el teclado.";

fn recoger(motor: &mut MotorLector, inicio: Instant) -> Result<Vec<f32>, Box<dyn Error>> {
    let limite = Instant::now() + Duration::from_secs(30);
    let mut pcm = Vec::new();
    let mut bloque = [0.0_f32; 1024];
    let mut primera = false;
    loop {
        if Instant::now() >= limite {
            return Err("plazo de PCM agotado".into());
        }
        let trozo = motor.sintetizar_por_orden(&mut bloque)?;
        if trozo.muestras > bloque.len() {
            return Err("longitud de bloque inválida".into());
        }
        if trozo.muestras > 0 && !primera {
            println!(
                "primer_pcm_ms={:.3}",
                inicio.elapsed().as_secs_f64() * 1000.0
            );
            primera = true;
        }
        pcm.extend_from_slice(&bloque[..trozo.muestras]);
        if trozo.terminado {
            break;
        }
        if trozo.muestras == 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    if pcm.is_empty() || !pcm.iter().all(|v| v.is_finite()) || !pcm.iter().any(|v| *v != 0.0) {
        return Err("PCM vacío, no finito o silencioso".into());
    }
    Ok(pcm)
}

fn guardar(ruta: &Path, pcm: &[f32]) -> Result<(), Box<dyn Error>> {
    let mut archivo = BufWriter::new(File::create(ruta)?);
    for muestra in pcm {
        archivo.write_all(&muestra.to_le_bytes())?;
    }
    archivo.flush()?;
    Ok(())
}

fn hablar(motor: &mut MotorLector, eco: bool) -> Result<Vec<f32>, Box<dyn Error>> {
    let inicio = Instant::now();
    if eco {
        iniciar_eco(motor, "a", ClaveClipCaracter::Letra('a'))?;
    } else {
        motor.iniciar(TEXTO, Prioridad::Encolar)?;
    }
    recoger(motor, inicio)
}

fn cortar_orden_larga(motor: &mut MotorLector) -> Result<(), Box<dyn Error>> {
    motor.iniciar(LARGO, Prioridad::Encolar)?;
    let limite = Instant::now() + Duration::from_secs(30);
    let mut muestra = [0.0_f32; 1];
    loop {
        if Instant::now() >= limite {
            return Err("plazo de inicio de orden larga agotado".into());
        }
        let trozo = motor.sintetizar_por_orden(&mut muestra)?;
        if trozo.muestras > 0 {
            break;
        }
        if trozo.terminado {
            return Err("orden larga terminó sin PCM".into());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    motor.control().cortar()?;
    Ok(())
}

fn comparar(nombre: &str, antes: &[f32], despues: &[f32]) -> Result<(), Box<dyn Error>> {
    let iguales = antes.len() == despues.len()
        && antes
            .iter()
            .zip(despues)
            .all(|(a, b)| a.to_bits() == b.to_bits());
    println!(
        "{nombre}: antes={} despues={} bits_iguales={iguales}",
        antes.len(),
        despues.len()
    );
    if !iguales {
        return Err(format!("PCM distinto después del corte: {nombre}").into());
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if args.len() != 9 {
        return Err(
            "uso: ORT JSON ENCODER DECODER PAQUETE DIRECTORIO TONO VELOCIDAD DURACION".into(),
        );
    }
    fs::create_dir_all(&args[5])?;
    let paquete = PaqueteDaniela::abrir(&args[4])?;
    let clip_a: Vec<f32> = paquete
        .buscar_clave("letra/U+0061")
        .ok_or("falta letra/U+0061 en el paquete")?
        .muestras()
        .collect();
    if clip_a.is_empty() || !clip_a.iter().all(|v| v.is_finite()) {
        return Err("clip del paquete vacío o no finito".into());
    }
    let porcentaje: u8 = args[6].to_str().ok_or("tono inválido")?.parse()?;
    let velocidad: u16 = args[7].to_str().ok_or("velocidad inválida")?.parse()?;
    let duracion: u8 = args[8].to_str().ok_or("duración inválida")?.parse()?;
    let variante = format!("{porcentaje}-{velocidad}-{duracion}");
    {
        println!("tono={porcentaje} velocidad={velocidad} duracion={duracion}");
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
        let piper =
            Piper::crear_con_respaldo_y_paquete(preparacion, modelos, Some(args[4].clone()))
                .map_err(|(error, _)| error)?;
        let mut motor = MotorLector::Daniela(piper);
        println!("frecuencia_hz={}", motor.frecuencia());
        println!("voz inicial");
        let voz = hablar(&mut motor, false)?;
        println!("clip inicial");
        let clip = hablar(&mut motor, true)?;
        if porcentaje == 100 && duracion == 100 {
            comparar("clip frente al paquete", &clip_a, &clip)?;
        }
        guardar(&args[5].join(format!("voz-{variante}.f32le")), &voz)?;
        guardar(&args[5].join(format!("a-{variante}.f32le")), &clip)?;
        cortar_orden_larga(&mut motor)?;
        println!("clip tras corte");
        let clip_despues = hablar(&mut motor, true)?;
        println!("voz tras corte");
        let voz_despues = hablar(&mut motor, false)?;
        comparar("clip", &clip, &clip_despues)?;
        comparar("voz", &voz, &voz_despues)?;
        guardar(
            &args[5].join(format!("voz-{variante}-tras-corte.f32le")),
            &voz_despues,
        )?;
        guardar(
            &args[5].join(format!("a-{variante}-tras-corte.f32le")),
            &clip_despues,
        )?;
    }
    Ok(())
}
