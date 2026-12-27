use aplicacion::MotorVoz;
use dominio::Prioridad;
use infraestructura_voz::{
    ConfiguracionEspeak, Espeak, EstadoFonemas, ModelosDaniela, Piper, solicitar_ipa_daniela,
};
use std::path::PathBuf;
use std::time::{Duration, Instant};

type Fallo = Box<dyn std::error::Error>;

fn modelos() -> ModelosDaniela {
    let voz = PathBuf::from(std::env::var_os("BLINDTEXT_VOZ").unwrap());
    ModelosDaniela {
        biblioteca: PathBuf::from(std::env::var_os("BLINDTEXT_ORT").unwrap()),
        json: voz.join("es_AR-daniela-high.onnx.json"),
        codificador: voz.join("transmision/es_AR-daniela-high.encoder.onnx"),
        decodificador: voz.join("transmision/es_AR-daniela-high.decoder.onnx"),
        hilos: 2,
    }
}

fn ipa(espeak: &mut Espeak, frase: &str) -> Result<String, Fallo> {
    let fin = Instant::now() + Duration::from_secs(5);
    let id = solicitar_ipa_daniela(espeak, frase, fin)?;
    let mut zona = [0; 4096];
    loop {
        if Instant::now() >= fin {
            return Err("plazo de fonemas agotado".into());
        }
        match espeak.recoger_fonemas(id, &mut zona)? {
            EstadoFonemas::Listo { longitud } => {
                return Ok(std::str::from_utf8(&zona[..longitud])?.to_owned());
            }
            EstadoFonemas::Pendiente => std::thread::park_timeout(Duration::from_millis(100)),
        }
    }
}

fn primer_pcm<M: MotorVoz>(motor: &mut M) -> Result<(usize, Duration), Fallo>
where
    M::Error: std::error::Error + 'static,
{
    let inicio = Instant::now();
    let plazo = inicio + Duration::from_secs(8);
    let mut muestras = [0.0; 512];
    while Instant::now() < plazo {
        let trozo = motor.sintetizar(&mut muestras)?;
        if let Some(indice) = muestras[..trozo.muestras].iter().position(|m| *m != 0.0) {
            return Ok((indice, inicio.elapsed()));
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    Err("plazo de primer PCM agotado".into())
}

fn main() -> Result<(), Fallo> {
    let preparacion = ffi_espeak::PreparacionEspeak::nueva_con_trozo(60)?;
    let mut espeak = Espeak::crear(preparacion, ConfiguracionEspeak::default())?;
    espeak.registrar_consumidor(std::thread::current())?;
    let mut daniela = Piper::crear_para_ipa(modelos())?;
    assert_eq!(espeak.frecuencia(), daniela.frecuencia());
    assert_eq!(
        ipa(&mut espeak, "Hola, ¿cómo estás? Bien.")?,
        "ˈola, kˈomo estˈas?bjˈen."
    );
    let frase = "La ventana está abierta y los documentos esperan en la mesa. ".repeat(8);
    let texto = ipa(&mut espeak, &frase)?;
    for tecla in ["a", "b", "c", "d"] {
        daniela.iniciar_ipa_adaptado(&texto, Prioridad::Interrumpir)?;
        espeak.iniciar(tecla, Prioridad::Interrumpir)?;
        let inicio = Instant::now();
        let (_, rapido) = primer_pcm(&mut espeak)?;
        let (_, neuronal) = primer_pcm(&mut daniela)?;
        println!(
            "tecla={tecla} espeak_us={} espera_daniela_us={} total_us={}",
            rapido.as_micros(),
            neuronal.as_micros(),
            inicio.elapsed().as_micros()
        );
        daniela.control().cortar()?;
        let trozo = daniela.sintetizar(&mut [0.0; 19])?;
        assert_eq!(trozo.muestras, 0);
    }
    Ok(())
}
