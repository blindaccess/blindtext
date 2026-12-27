use std::error::Error;
use std::ffi::CStr;
use std::io;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use ffi_espeak::{MotorEspeak, PreparacionEspeak};

const CASOS: [(&str, &CStr, &CStr); 3] = [
    ("boton", c"Aceptar", c"Aceptar, botón"),
    ("entrada", c"Dirección de correo electrónico", c"Dirección de correo electrónico, campo de texto, editable y obligatorio"),
    (
        "descripcion",
        c"Guardar preferencias",
        c"Guardar preferencias, botón. Guarda en este perfil los ajustes de voz, navegación, acentos, puntuación, selección de objetos y lectura de la ventana principal.",
    ),
];

fn primera(motor: &mut MotorEspeak, texto: &CStr) -> Result<(u128, u128), Box<dyn Error>> {
    let inicio = Instant::now();
    let mut callback = None;
    let mut pcm = None;
    motor.sintetizar(
        texto,
        |muestras| {
            callback.get_or_insert_with(|| inicio.elapsed().as_nanos());
            if muestras.iter().any(|muestra| *muestra != 0) {
                pcm = Some(inicio.elapsed().as_nanos());
            }
            pcm.is_none()
        },
        &AtomicBool::new(false),
    )?;
    callback
        .zip(pcm)
        .ok_or_else(|| io::Error::other("eSpeak no dio PCM").into())
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut motor = PreparacionEspeak::nueva_con_trozo(60)?.adoptar();
    println!("caso,orden,callback_ns,primer_pcm_ns");
    for (caso, nombre, frase) in CASOS {
        for corrida in 0..128 {
            let ordenes = if corrida % 2 == 0 {
                [("nombre", nombre), ("frase", frase)]
            } else {
                [("frase", frase), ("nombre", nombre)]
            };
            for (orden, texto) in ordenes {
                let (callback, pcm) = primera(&mut motor, texto)?;
                if corrida >= 8 {
                    println!("{caso},{orden},{callback},{pcm}");
                }
            }
        }
    }
    Ok(())
}
