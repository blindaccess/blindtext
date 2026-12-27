//! Probe of the same owner against the session's null sink.
use std::error::Error;
use std::fs;
use std::io;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use aplicacion::SalidaAudio;
use ffi_pipewire::{
    BibliotecaPipewire, ConfiguracionSalida, EstadoSalida, FlujoSalida, ProcesarAudio,
};
use infraestructura_audio::{ProcesadorAudio, ProductorAudio, crear_flujo_audio};

use super::super::cola::{Dueno, Indole, Motores, Prioridad};

const BLOQUE: usize = 64;
const PAUSA: Duration = Duration::from_millis(1);
const PLAZO: Duration = Duration::from_secs(60);
const SIN_PROGRESO: Duration = Duration::from_secs(15);
type Resultado<T> = Result<T, Box<dyn Error>>;

#[derive(Default)]
struct Observacion {
    copiadas: AtomicUsize,
    senial: AtomicBool,
    invalida: AtomicBool,
}
struct Receptor {
    procesador: ProcesadorAudio<BLOQUE>,
    observacion: Arc<Observacion>,
}
impl ProcesarAudio for Receptor {
    fn procesar(&mut self, destino: &mut [f32]) {
        let resumen = self.procesador.procesar(destino);
        if resumen.desconectado || resumen.descartadas > 0 || destino.iter().any(|m| !m.is_finite())
        {
            self.observacion.invalida.store(true, Ordering::Release);
        }
        if resumen.primera_no_nula.is_some() {
            self.observacion.senial.store(true, Ordering::Release);
        }
        self.observacion
            .copiadas
            .fetch_add(resumen.copiadas, Ordering::Release);
    }
}

/// The caller must first check that both engines produce 22,050 Hz.
pub(super) fn probar(dueno: &mut Dueno<impl Motores>) -> Resultado<()> {
    comprobar_sesion_privada()?;
    dueno
        .cortar()
        .map_err(|e| io::Error::other(format!("corte inicial: {e:?}")))?;
    let primero = dueno
        .encolar(
            Indole::Rapida,
            "La ventana está abierta.",
            Prioridad::Encolar,
        )
        .map_err(|e| io::Error::other(format!("encolar rápida: {e:?}")))?;
    let segundo = dueno
        .encolar(
            Indole::Neuronal,
            "Los documentos están listos.",
            Prioridad::Encolar,
        )
        .map_err(|e| io::Error::other(format!("encolar neuronal: {e:?}")))?;
    let biblioteca = BibliotecaPipewire::cargar()?;
    let (control, mut productor, procesador) = crear_flujo_audio::<BLOQUE>(1024)?;
    let marca = control
        .actual()
        .ok_or_else(|| io::Error::other("marca ausente"))?;
    productor.preparar_generacion(&marca)?;
    let observacion = Arc::new(Observacion::default());
    let receptor = Receptor {
        procesador,
        observacion: Arc::clone(&observacion),
    };
    let config = ConfiguracionSalida::nueva(22_050, 128, 4096)?;
    let mut flujo = FlujoSalida::nuevo(&biblioteca, config, receptor)?;
    let resultado = ejecutar(
        dueno,
        &mut productor,
        &mut flujo,
        &observacion,
        [primero, segundo],
    );
    if resultado.is_err() {
        let _ = productor.cortar();
    }
    let cierre = flujo.cerrar();
    resultado?;
    cierre?;
    Ok(())
}

fn ejecutar(
    dueno: &mut Dueno<impl Motores>,
    productor: &mut ProductorAudio<BLOQUE>,
    flujo: &mut FlujoSalida<Receptor>,
    observacion: &Observacion,
    esperados: [u64; 2],
) -> Resultado<()> {
    enlazar()?;
    let absoluto = Instant::now() + PLAZO;
    while matches!(
        flujo.estado(),
        EstadoSalida::Conectando | EstadoSalida::Pausado
    ) {
        if Instant::now() >= absoluto {
            return Err(io::Error::other("plazo de conexión").into());
        }
        std::thread::sleep(PAUSA);
    }
    let mut limite = Instant::now() + SIN_PROGRESO;
    let mut aceptadas = 0_usize;
    let mut copiadas_anteriores = 0;
    let mut inicios = Vec::with_capacity(2);
    let mut senial_por_orden = [false; 2];
    let mut pcm = [0.0_f32; 4096];
    loop {
        comprobar(flujo, observacion, absoluto, limite)?;
        let trozo = dueno
            .drenar(&mut pcm)
            .map_err(|e| io::Error::other(format!("drenar: {e:?}")))?;
        if let Some(id) = trozo.inicio {
            if esperados.get(inicios.len()) != Some(&id) {
                return Err(io::Error::other("inicio inesperado").into());
            }
            inicios.push(id);
        }
        let muestras = pcm
            .get(..trozo.muestras)
            .ok_or_else(|| io::Error::other("tamaño PCM inválido"))?;
        if muestras.iter().any(|m| !m.is_finite()) {
            return Err(io::Error::other("PCM no finito").into());
        }
        if !muestras.is_empty() {
            let indice = inicios
                .len()
                .checked_sub(1)
                .ok_or_else(|| io::Error::other("PCM sin inicio"))?;
            senial_por_orden[indice] |= muestras.iter().any(|m| *m != 0.0);
        }
        let mut resto = muestras;
        while !resto.is_empty() {
            comprobar(flujo, observacion, absoluto, limite)?;
            let escritas = productor.escribir(resto)?;
            resto = resto
                .get(escritas..)
                .ok_or_else(|| io::Error::other("aceptación inválida"))?;
            aceptadas += escritas;
            if escritas > 0 {
                limite = Instant::now() + SIN_PROGRESO;
            } else {
                std::thread::sleep(PAUSA);
            }
        }
        let copiadas = observacion.copiadas.load(Ordering::Acquire);
        if copiadas > copiadas_anteriores {
            copiadas_anteriores = copiadas;
            limite = Instant::now() + SIN_PROGRESO;
        }
        if trozo.terminado {
            break;
        }
        if trozo.muestras == 0 {
            std::thread::sleep(PAUSA);
        }
    }
    if inicios != esperados || aceptadas == 0 || senial_por_orden != [true; 2] {
        return Err(io::Error::other(format!("inicios o PCM inválidos: {inicios:?}")).into());
    }
    finalizar(
        productor,
        flujo,
        observacion,
        aceptadas,
        absoluto,
        limite,
        copiadas_anteriores,
    )?;
    println!(
        "dueno_pipewire frecuencia=22050 reloj=48000 inicios={inicios:?} aceptadas={aceptadas} copiadas={aceptadas} senial_finita=si"
    );
    Ok(())
}

fn finalizar(
    productor: &mut ProductorAudio<BLOQUE>,
    flujo: &mut FlujoSalida<Receptor>,
    observacion: &Observacion,
    aceptadas: usize,
    absoluto: Instant,
    mut limite: Instant,
    mut copiadas_anteriores: usize,
) -> Resultado<()> {
    productor.terminar_frase();
    loop {
        comprobar(flujo, observacion, absoluto, limite)?;
        let copiadas = observacion.copiadas.load(Ordering::Acquire);
        if copiadas == aceptadas {
            break;
        }
        if copiadas > aceptadas {
            return Err(io::Error::other("más copias que muestras aceptadas").into());
        }
        if copiadas > copiadas_anteriores {
            copiadas_anteriores = copiadas;
            limite = Instant::now() + SIN_PROGRESO;
        }
        std::thread::sleep(PAUSA);
    }
    if !observacion.senial.load(Ordering::Acquire) {
        return Err(io::Error::other("audio sin señal").into());
    }
    let tiempo = flujo.tiempo()?;
    if tiempo.rate_num == 0 || u64::from(tiempo.rate_denom) != u64::from(tiempo.rate_num) * 48_000 {
        return Err(io::Error::other("reloj PipeWire distinto de 48 kHz").into());
    }
    let entregadas = flujo.entregadas();
    while flujo.entregadas() == entregadas {
        comprobar(flujo, observacion, absoluto, limite)?;
        std::thread::sleep(PAUSA);
    }
    comprobar(flujo, observacion, absoluto, limite)?;
    Ok(())
}

fn comprobar(
    flujo: &FlujoSalida<Receptor>,
    obs: &Observacion,
    absoluto: Instant,
    limite: Instant,
) -> Resultado<()> {
    if Instant::now() >= absoluto || Instant::now() >= limite {
        return Err(io::Error::other("plazo de audio").into());
    }
    if let Some(causa) = flujo.causa_fallo() {
        return Err(io::Error::other(format!("fallo PipeWire: {causa:?}")).into());
    }
    if flujo.estado() != EstadoSalida::Reproduciendo || obs.invalida.load(Ordering::Acquire) {
        return Err(io::Error::other("flujo o PCM inválido").into());
    }
    Ok(())
}

fn enlazar() -> io::Result<()> {
    let mut hijo = Command::new("python3")
        .arg("-B")
        .arg("scripts/enlazar-flujo-nulo.py")
        .arg(std::process::id().to_string())
        .stdin(Stdio::null())
        .spawn()?;
    let limite = Instant::now() + Duration::from_secs(12);
    loop {
        if let Some(estado) = hijo.try_wait()? {
            return if estado.success() {
                Ok(())
            } else {
                Err(io::Error::other("falló enlace nulo"))
            };
        }
        if Instant::now() >= limite {
            let _ = hijo.kill();
            let _ = hijo.wait();
            return Err(io::Error::other("plazo de enlace nulo"));
        }
        std::thread::sleep(PAUSA);
    }
}

fn comprobar_sesion_privada() -> io::Result<()> {
    let error = || io::Error::other("se requiere sesión de audio nulo privada");
    if [
        "PIPEWIRE_RUNTIME_DIR",
        "PIPEWIRE_REMOTE",
        "PIPEWIRE_CORE",
        "PIPEWIRE_PROPS",
    ]
    .iter()
    .any(|clave| std::env::var_os(clave).is_some())
    {
        return Err(error());
    }
    let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").ok_or_else(error)?);
    let raiz = runtime
        .parent()
        .and_then(Path::file_name)
        .and_then(|nombre| nombre.to_str());
    if !runtime.is_absolute()
        || !raiz.is_some_and(|nombre| nombre.starts_with("blindtext-sesion-audio."))
        || runtime.file_name().is_none_or(|nombre| nombre != "runtime")
        || fs::symlink_metadata(&runtime)?.permissions().mode() & 0o777 != 0o700
        || !fs::symlink_metadata(runtime.join("pipewire-0"))?
            .file_type()
            .is_socket()
    {
        return Err(error());
    }
    let pid = std::env::var("BLINDTEXT_PIPEWIRE_PID")
        .ok()
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|&n| n > 1)
        .ok_or_else(error)?;
    let proceso = PathBuf::from(format!("/proc/{pid}"));
    if fs::read_link(proceso.join("exe"))?
        .file_name()
        .is_none_or(|nombre| nombre != "pipewire")
    {
        return Err(error());
    }
    let entorno = fs::read(proceso.join("environ"))?;
    if !entorno.split(|&b| b == 0).any(|entrada| {
        entrada.strip_prefix(b"XDG_RUNTIME_DIR=") == Some(runtime.as_os_str().as_encoded_bytes())
    }) {
        return Err(error());
    }
    Ok(())
}
