use concurrencia::ContadorGeneracion;
use ffi_onnxruntime::{HilosSesion, RuntimeOnnx};
use infraestructura_voz::piper::{
    AceptacionPcmPiper, AreaCodificacionPiper, CodificadorPiper, ConfiguracionPiper,
    DecodificadorPiper, EstadoFlujoPiper, FlujoTramosPiper, TamanosTramosPiper, VigenciaPiper,
};
use std::{
    error::Error,
    fs, io,
    num::{NonZeroU8, NonZeroUsize},
    path::PathBuf,
    time::Duration,
};

pub fn sintetizar() -> Result<Vec<f32>, Box<dyn Error>> {
    let ort = PathBuf::from(std::env::var_os("BLINDTEXT_ORT").ok_or("falta BLINDTEXT_ORT")?);
    let voz = PathBuf::from(std::env::var_os("BLINDTEXT_VOZ").ok_or("falta BLINDTEXT_VOZ")?);
    let base = "es_AR-daniela-high";
    let config = ConfiguracionPiper::desde_json(&fs::read(voz.join(format!("{base}.onnx.json")))?)?;
    if config.frecuencia_hz() != 22_050 {
        return Err("frecuencia Piper distinta de 22050".into());
    }
    let frase = "La ventana está abierta, el correo llegó esta mañana y los documentos están listos para leer.";
    let fonemas = super::entrada::fonemas(Some(frase.as_ref()), &config)?;
    let necesarios = config.cantidad_ids(&fonemas)?;
    if necesarios > 4096 {
        return Err("demasiados identificadores".into());
    }
    let runtime = RuntimeOnnx::cargar(&ort)?;
    let entorno = runtime.crear_entorno(NonZeroU8::MIN.saturating_add(1))?;
    let encoder = fs::read(voz.join("transmision").join(format!("{base}.encoder.onnx")))?;
    let decoder = fs::read(voz.join("transmision").join(format!("{base}.decoder.onnx")))?;
    let codificador =
        CodificadorPiper::preparar(&entorno, &encoder, &config, HilosSesion::Compartidos)?;
    let decodificador =
        DecodificadorPiper::preparar_daniela(&entorno, &decoder, HilosSesion::Compartidos, 16)?;
    let mut ids = vec![0; necesarios];
    let mut area = AreaCodificacionPiper::nueva(&mut ids);
    let latente = codificador.codificar(&fonemas, &mut area)?;
    let generaciones = ContadorGeneracion::nuevo();
    let vigencia = VigenciaPiper::de_orden(&generaciones, generaciones.actual());
    let maximo = NonZeroUsize::MIN.saturating_add(127);
    let tamanos = TamanosTramosPiper::nuevo(
        NonZeroUsize::MIN.saturating_add(1),
        NonZeroUsize::MIN.saturating_add(63),
        maximo,
    )?;
    let (mut flujo, _cancelacion) =
        FlujoTramosPiper::nuevo(&decodificador, &latente, &config, tamanos, vigencia)?;
    let mut espacio = vec![0.0; decodificador.capacidad_area(maximo)?];
    let mut pcm = Vec::new();
    loop {
        match flujo.emitir_siguiente(&mut espacio, |trozo, _| {
            pcm.extend_from_slice(trozo);
            AceptacionPcmPiper::Encolado {
                audio_pendiente: Duration::ZERO,
            }
        })? {
            EstadoFlujoPiper::Emitido(_) => (),
            EstadoFlujoPiper::Terminado => break,
            otro => return Err(io::Error::other(format!("Piper interrumpido: {otro:?}")).into()),
        }
    }
    if pcm.is_empty() || pcm.iter().any(|x| !x.is_finite()) {
        return Err("PCM vacío o no finito".into());
    }
    Ok(pcm)
}
