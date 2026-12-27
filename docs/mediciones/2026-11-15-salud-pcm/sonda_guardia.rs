//! Temporary Linux probe: one preparation and one reclaim per process.
#![cfg(target_os = "linux")]

use std::sync::atomic::AtomicBool;
use std::time::Instant;

use ffi_espeak::{ErrorEspeak, MotorEspeak, PreparacionEspeak};

fn main() {
    let inicio = Instant::now();
    let resultado = PreparacionEspeak::nueva();
    println!("preparacion_ns={}", inicio.elapsed().as_nanos());
    match resultado {
        Ok(mut preparacion) => {
            println!("preparacion=ok");
            match preparacion.catalogo_voces() {
                Ok(catalogo) => println!("catalogo=ok voces={}", catalogo.voces().len()),
                Err(error) => println!("catalogo=error detalle={error:?}"),
            }
            armar();
            let mut motor = preparacion.adoptar();
            println!("adopcion=ok frecuencia={}", motor.frecuencia());
            sintetizar(&mut motor);
            drop(motor);
            println!("cierre_motor=drop_retornado");
        }
        Err(error) => registrar_error("preparacion", &error),
    }
    registrar_bibliotecas();
    match PreparacionEspeak::nueva() {
        Err(ErrorEspeak::CicloReclamado) => println!("segunda=ciclo_reclamado"),
        Err(error) => registrar_error("segunda", &error),
        Ok(preparacion) => {
            println!("segunda=inesperadamente_ok");
            drop(preparacion);
            println!("cierre_segunda=drop_retornado");
        }
    }
}

fn sintetizar(motor: &mut MotorEspeak) {
    let mut cantidad = 0_usize;
    let mut energia = 0_u128;
    let resultado = motor.sintetizar(
        c"a",
        |muestras| {
            cantidad = cantidad.saturating_add(muestras.len());
            for &muestra in muestras {
                energia += u128::from(muestra.unsigned_abs()).pow(2);
            }
            cantidad < 1_000_000
        },
        &AtomicBool::new(false),
    );
    println!("sintesis={resultado:?} muestras={cantidad} energia_cuadrados={energia}");
}

fn registrar_error(etapa: &str, error: &ErrorEspeak) {
    match error {
        ErrorEspeak::Estado { operacion, estado } => {
            println!("{etapa}=error operacion={operacion:?} estado={estado}");
        }
        otro => println!("{etapa}=error detalle={otro:?}"),
    }
}

fn registrar_bibliotecas() {
    match std::fs::read_to_string("/proc/self/maps") {
        Ok(mapas) => {
            for linea in mapas.lines() {
                let Some((_, ruta)) = linea.split_once('/') else {
                    continue;
                };
                if ruta.contains("libespeak-ng.so") {
                    println!("biblioteca_cargada=/{ruta}");
                }
            }
        }
        Err(error) => println!("mapas=error detalle={error:?}"),
    }
}

fn armar() {
    if let Some(ruta) = std::env::var_os("BLINDTEXT_ESPEAK_ARMAR")
        && let Err(error) = std::fs::write(ruta, b"armado")
    {
        eprintln!("no se pudo armar la inyección: {error}");
        std::process::exit(2);
    }
}
