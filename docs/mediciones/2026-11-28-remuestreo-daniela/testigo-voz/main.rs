mod entrada;
mod voz;
use aplicacion::SalidaAudio;
use ffi_pipewire::{
    BibliotecaPipewire, ConfiguracionSalida, EstadoSalida, FlujoSalida, ProcesarAudio,
};
use infraestructura_audio::{ProcesadorAudio, crear_flujo_audio};
use std::{
    error::Error,
    io,
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const RATE: u32 = 22_050;
const N: usize = 64;
const MAX: usize = 4096;
const SAMPLES: usize = RATE as usize * 3;
#[derive(Default)]
struct Obs {
    copiadas: AtomicUsize,
    invalida: AtomicBool,
}
struct Receptor {
    procesador: ProcesadorAudio<N>,
    mono: [f32; MAX],
    obs: Arc<Obs>,
}
impl ProcesarAudio for Receptor {
    fn canales(&self) -> u8 {
        2
    }
    fn procesar(&mut self, salida: &mut [f32]) {
        let cuadros = (salida.len() / 2).min(MAX);
        let r = self.procesador.procesar_y_avisar(&mut self.mono[..cuadros]);
        if r.desconectado || r.descartadas > 0 || salida.len() != cuadros * 2 {
            self.obs.invalida.store(true, Ordering::Release);
        }
        for (par, muestra) in salida.chunks_exact_mut(2).zip(&self.mono[..cuadros]) {
            par[0] = *muestra;
            par[1] = *muestra;
        }
        self.obs.copiadas.fetch_add(r.copiadas, Ordering::Release);
    }
}
fn main() -> Result<(), Box<dyn Error>> {
    let runtime = std::env::var("XDG_RUNTIME_DIR")?;
    if !runtime.contains("/blindtext-sesion-audio.")
        || std::env::var_os("BLINDTEXT_PIPEWIRE_PID").is_none()
    {
        return Err(io::Error::other("requiere scripts/audio-nulo.sh").into());
    }
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let pcm_voz = if args.is_empty() {
        None
    } else if args.len() == 2 && args[0] == "--voz" {
        let pcm = voz::sintetizar()?;
        let mut archivo = std::fs::File::create(&args[1])?;
        use std::io::Write;
        for muestra in &pcm {
            archivo.write_all(&muestra.to_le_bytes())?;
        }
        archivo.flush()?;
        Some(pcm)
    } else {
        return Err(io::Error::other("uso: testigo_remuestreo [--voz fuente.f32le]").into());
    };
    let biblioteca = BibliotecaPipewire::cargar()?;
    let (control, mut productor, procesador) = crear_flujo_audio::<N>(128)?;
    productor.preparar_generacion(
        &control
            .actual()
            .ok_or_else(|| io::Error::other("sin marca"))?,
    )?;
    let procesador = procesador
        .con_fundido_corte(96)?
        .con_despertar(thread::current())
        .con_frecuencia(RATE);
    let obs = Arc::new(Obs::default());
    let receptor = Receptor {
        procesador,
        mono: [0.0; MAX],
        obs: Arc::clone(&obs),
    };
    let configuracion = ConfiguracionSalida::estereo(RATE, 256, MAX)?.con_latencia_en(48_000)?;
    let mut flujo = FlujoSalida::nuevo(&biblioteca, configuracion, receptor)?;
    let enlace = Command::new("python3")
        .arg("-B")
        .arg("scripts/enlazar-flujo-nulo.py")
        .arg(std::process::id().to_string())
        .stdin(Stdio::null())
        .status()?;
    if !enlace.success() {
        return Err(io::Error::other("falló el enlace").into());
    }
    let plazo = Instant::now() + Duration::from_secs(20);
    while matches!(
        flujo.estado(),
        EstadoSalida::Conectando | EstadoSalida::Pausado
    ) && Instant::now() < plazo
    {
        thread::sleep(Duration::from_millis(1));
    }
    let es_voz = pcm_voz.is_some();
    let pcm: Vec<f32> = pcm_voz.unwrap_or_else(|| {
        (0..SAMPLES)
            .map(|i| {
                (std::f64::consts::TAU * 1000.0 * i as f64 / f64::from(RATE)).sin() as f32 * 0.5
            })
            .collect()
    });
    let mut aceptadas = 0;
    while aceptadas < pcm.len() {
        if Instant::now() >= plazo
            || flujo.estado() != EstadoSalida::Reproduciendo
            || obs.invalida.load(Ordering::Acquire)
        {
            return Err(io::Error::other("falló o venció el flujo").into());
        }
        let n = productor.escribir(&pcm[aceptadas..])?;
        aceptadas += n;
        if n == 0 {
            thread::sleep(Duration::from_millis(1));
        }
    }
    productor.terminar_frase();
    while obs.copiadas.load(Ordering::Acquire) < aceptadas {
        if Instant::now() >= plazo
            || flujo.estado() != EstadoSalida::Reproduciendo
            || obs.invalida.load(Ordering::Acquire)
        {
            return Err(io::Error::other("consumo falló o venció").into());
        }
        thread::sleep(Duration::from_millis(1));
    }
    let copiadas = obs.copiadas.load(Ordering::Acquire);
    if copiadas != aceptadas {
        return Err(io::Error::other("copias inesperadas").into());
    }
    let tiempo = flujo.tiempo()?;
    if tiempo.rate_num == 0 || u64::from(tiempo.rate_denom) != u64::from(tiempo.rate_num) * 48_000 {
        return Err(io::Error::other("grafo distinto a 48 kHz").into());
    }
    let entregadas = flujo.entregadas();
    while flujo.entregadas() == entregadas {
        if Instant::now() >= plazo || flujo.estado() != EstadoSalida::Reproduciendo {
            return Err(io::Error::other("no avanzó la entrega").into());
        }
        thread::sleep(Duration::from_millis(1));
    }
    thread::sleep(Duration::from_millis(250));
    flujo.cerrar()?;
    if es_voz {
        println!(
            "voz frecuencia_cliente_hz={RATE} grafo_hz=48000 muestras_aceptadas={aceptadas} muestras_copiadas={copiadas}"
        );
    } else {
        println!(
            "tono_hz=1000 frecuencia_cliente_hz={RATE} grafo_hz=48000 muestras_aceptadas={aceptadas} muestras_copiadas={copiadas}"
        );
    }
    Ok(())
}
