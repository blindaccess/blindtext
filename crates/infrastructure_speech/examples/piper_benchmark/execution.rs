//! Prepares three fixed inputs and writes the observations once the inferences finish.

use std::error::Error;
use std::ffi::OsString;
use std::io::{self, Write};
use std::num::{NonZeroU8, NonZeroUsize};
use std::path::PathBuf;
use std::time::Duration;

use domain::DanielaDuration;
use ffi_onnxruntime::{EnvironmentOnnx, PolicyMemoryOrt, RuntimeOnnx};
use infrastructure_speech::piper::ConfigurationPiper;

use super::accelerator::{AcceleratorDaniela, read_accelerator};
use super::idle::{Idle, read_idle};
use super::measurement::{ErrorMeasurement, MeasurementPiper, MeterPiper, ProfileMeasurement};
use super::model::ModelProbe;

const USE: &str = concat!(
    "Uso: ORT_DISABLE_TELEMETRY=1 banco_piper /ruta/libonnxruntime voz.onnx.json ",
    "codificador decodificador repeticiones (1 a 100) [--perfil hilos,techo,margen,duracion] ",
    "[--sin-espera-activa] [--reposo-segundos N [--latido-segundos M]] [--politica normal|grandes|bloqueada|grandes-bloqueadas] ",
    "[--openvino cpu|gpu|npu /ruta/complemento].\n",
    "Hilos de 1 a 32, techo de 1 a 256 cuadros, margen de 0 a 256 por borde y duración de 55 a 150 %. ",
    "Reposo y latido de 1 a 60 segundos."
);
const REPETITIONS_MAXIMUM: u8 = 100;
const PROFILE_READER: &str = "2,128,13,100";
const THREADS_MAXIMUM: usize = 32;
// Five required arguments and twelve optional arguments.
const MAXIMUM_ARGUMENTS: usize = 17;
// Bounds the buffer and the size of each inference in the bench.
const FRAMES_MAXIMUM: usize = 256;

struct Arguments {
    library: PathBuf,
    json: PathBuf,
    serializer: PathBuf,
    message_decoder: PathBuf,
    repetitions: u8,
    options: Options,
    accelerator: Option<AcceleratorDaniela>,
}

struct Options {
    user_profile: ProfileMeasurement,
    without_wait_active: bool,
    idle: Idle,
    policy: PolicyMemoryOrt,
}

struct Profile {
    object_name: &'static str,
    phonemes: &'static str,
}

struct Row {
    user_profile: &'static str,
    repetition: u8,
    phonemes: usize,
    measurement: MeasurementPiper,
    idle: Option<Duration>,
}

const PROFILES: [Profile; 3] = [
    Profile {
        object_name: "corto",
        phonemes: "sˈi.",
    },
    Profile {
        object_name: "medio",
        phonemes: "la βentˈana estˈa aβjˈeɾta.",
    },
    Profile {
        object_name: "largo",
        phonemes: concat!(
            "la βentˈana estˈa aβjˈeɾta. el koreˈo ʝeɣˈo estˈa maɲˈana. ",
            "los dokumˈentos estˈan lˈistos pˈaɾa leˈeɾ."
        ),
    },
];

pub(super) fn execute() -> Result<(), Box<dyn Error>> {
    let call_arguments = read_arguments()?;
    let configuration =
        ConfigurationPiper::desde_json(&super::regular_file::read(&call_arguments.json)?)?;
    let serializer =
        ModelProbe::open_resource(&call_arguments.serializer, call_arguments.options.policy)?;
    let message_decoder = ModelProbe::open_resource(
        &call_arguments.message_decoder,
        call_arguments.options.policy,
    )?;
    let runtime = RuntimeOnnx::load_data(&call_arguments.library)?;
    let environment = create_environment(&runtime, &call_arguments)?;
    let mut meter = MeterPiper::new_item(
        &environment,
        (&serializer, &message_decoder),
        &configuration,
        &call_arguments.options.user_profile,
        call_arguments.accelerator.as_ref(),
    )?;
    let idle = call_arguments.options.idle;
    let rows = measure_profiles(&mut meter, call_arguments.repetitions, idle)?;
    write_csv(io::stdout().lock(), &rows, configuration.frequency_hz()).map_err(Into::into)
}

fn create_environment<'a>(
    runtime: &'a RuntimeOnnx,
    call_arguments: &Arguments,
) -> Result<EnvironmentOnnx<'a>, Box<dyn Error>> {
    let threads = call_arguments.options.user_profile.threads_intra;
    let mut environment = if call_arguments.options.without_wait_active {
        runtime.create_environment_without_wait_active(threads)
    } else {
        runtime.create_environment(threads)
    }?;
    if let Some(accelerator) = &call_arguments.accelerator {
        accelerator.apply(&mut environment, threads)?;
    }
    Ok(environment)
}

// Bound argument collection and let the parser reject an extra argument.
fn read_arguments() -> Result<Arguments, &'static str> {
    let call_arguments: Vec<_> = std::env::args_os()
        .skip(1)
        .take(MAXIMUM_ARGUMENTS + 1)
        .collect();
    parse_arguments(&call_arguments)
}

// Validate the complete command before opening any model files.
fn parse_arguments(call_arguments: &[OsString]) -> Result<Arguments, &'static str> {
    if call_arguments.len() > MAXIMUM_ARGUMENTS {
        return Err(USE);
    }
    let [
        library,
        json,
        serializer,
        message_decoder,
        repetitions,
        options @ ..,
    ] = call_arguments
    else {
        return Err(USE);
    };
    let (accelerator, options) = read_accelerator(options).ok_or(USE)?;
    let options = read_options(options)?;
    let repetitions = repetitions
        .to_str()
        .and_then(|spoken_text| spoken_text.parse::<u8>().ok())
        .filter(|quantity| (1..=REPETITIONS_MAXIMUM).contains(quantity))
        .ok_or(USE)?;
    Ok(Arguments {
        library: library.into(),
        json: json.into(),
        serializer: serializer.into(),
        message_decoder: message_decoder.into(),
        repetitions,
        options,
        accelerator,
    })
}

fn read_options(options: &[OsString]) -> Result<Options, &'static str> {
    let (policy, options) = read_policy(options)?;
    let (idle, remainder) = read_idle(options).ok_or(USE)?;
    let (user_profile, without_wait_active) = match remainder {
        [user_profile @ .., last_entry] if last_entry == "--sin-espera-activa" => {
            (user_profile, true)
        }
        _ => (remainder, false),
    };
    let spoken_text = match user_profile {
        [] => PROFILE_READER,
        [selection_option, input_value] if selection_option == "--perfil" => {
            input_value.to_str().ok_or(USE)?
        }
        _ => return Err(USE),
    };
    Ok(Options {
        user_profile: read_profile(spoken_text).ok_or(USE)?,
        without_wait_active,
        idle,
        policy,
    })
}

/// The memory policy of the two graphs (map-ort). It goes at the end, after the others.
fn read_policy(options: &[OsString]) -> Result<(PolicyMemoryOrt, &[OsString]), &'static str> {
    let [remainder @ .., selection_option, input_value] = options else {
        return Ok((PolicyMemoryOrt::Normal, options));
    };
    if selection_option != "--politica" {
        return Ok((PolicyMemoryOrt::Normal, options));
    }
    let policy = match input_value.to_str() {
        Some("normal") => PolicyMemoryOrt::Normal,
        Some("grandes") => PolicyMemoryOrt::PagesLarge,
        Some("bloqueada") => PolicyMemoryOrt::Blocked,
        Some("grandes-bloqueadas") => PolicyMemoryOrt::PagesLargeBlocked,
        _ => return Err(USE),
    };
    Ok((policy, remainder))
}

fn read_profile(spoken_text: &str) -> Option<ProfileMeasurement> {
    // Four integers of up to three digits, between three commas.
    if spoken_text.len() > 15 {
        return None;
    }
    let parts: Vec<_> = spoken_text.split(',').collect();
    let [threads, ceiling, margin, duration] = parts.as_slice() else {
        return None;
    };
    let percentage = u8::try_from(read_integer(duration, usize::from(u8::MAX))?).ok()?;
    Some(ProfileMeasurement {
        threads_intra: read_threads(threads)?,
        ceiling: NonZeroUsize::new(read_integer(ceiling, FRAMES_MAXIMUM)?)?,
        margin: read_integer(margin, FRAMES_MAXIMUM)?,
        duration: DanielaDuration::new_item(percentage)?,
    })
}

fn read_threads(spoken_text: &str) -> Option<NonZeroU8> {
    let threads = u8::try_from(read_integer(spoken_text, THREADS_MAXIMUM)?).ok()?;
    NonZeroU8::new(threads)
}

pub(super) fn read_integer(spoken_text: &str, greatest: usize) -> Option<usize> {
    if spoken_text.len() > 3 || !spoken_text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    spoken_text
        .parse()
        .ok()
        .filter(|&quantity| quantity <= greatest)
}

fn measure_profiles(
    meter: &mut MeterPiper<'_>,
    repetitions: u8,
    idle_plan: Idle,
) -> Result<Vec<Row>, ErrorMeasurement> {
    let profiles = PROFILES.map(|user_profile| {
        let sequence_length = user_profile.phonemes.chars().count();
        (user_profile, sequence_length)
    });
    let mut rows = Vec::with_capacity(usize::from(repetitions) * profiles.len());

    // Discards the first pass of each profile, with the same sessions and areas.
    for (user_profile, _) in &profiles {
        meter.measure(user_profile.phonemes)?;
    }
    for repetition in 1..=repetitions {
        for (user_profile, phonemes) in &profiles {
            let idle = idle_plan.wait(meter, PROFILES[0].phonemes)?;
            rows.push(Row {
                user_profile: user_profile.object_name,
                repetition,
                phonemes: *phonemes,
                measurement: meter.measure(user_profile.phonemes)?,
                idle,
            });
        }
    }
    Ok(rows)
}

fn write_csv(mut output_result: impl Write, rows: &[Row], frequency_hz: u32) -> io::Result<()> {
    let column_idle = if rows
        .first()
        .is_some_and(|row_entry| row_entry.idle.is_some())
    {
        ",reposo_ns"
    } else {
        ""
    };
    writeln!(
        output_result,
        "perfil,repeticion,fonemas,frecuencia_hz,muestras,primer_pcm_ns,hueco_ns,total_ns{column_idle}"
    )?;
    for row_entry in rows {
        write!(
            output_result,
            "{},{},{},{},{},{},{},{}",
            row_entry.user_profile,
            row_entry.repetition,
            row_entry.phonemes,
            frequency_hz,
            row_entry.measurement.samples,
            row_entry.measurement.first_pcm.as_nanos(),
            row_entry.measurement.gap.as_nanos(),
            row_entry.measurement.total.as_nanos()
        )?;
        if let Some(idle) = row_entry.idle {
            write!(output_result, ",{}", idle.as_nanos())?;
        }
        writeln!(output_result)?;
    }
    output_result.flush()
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // Keep memory policy, thread settings and the idle wait in the same run.
    #[test]
    fn accepts_all_options_and_rejects_trailing_arguments() {
        let mut args = [
            "runtime",
            "voice",
            "encoder",
            "decoder",
            "1",
            "--perfil",
            "2,128,13,62",
            "--sin-espera-activa",
            "--reposo-segundos",
            "10",
            "--latido-segundos",
            "2",
            "--politica",
            "normal",
        ]
        .map(OsString::from)
        .to_vec();
        let Ok(parsed) = parse_arguments(&args) else {
            panic!("could not parse full benchmark options");
        };
        assert_eq!(parsed.options.idle.duration, Duration::from_secs(10));
        assert_eq!(parsed.options.idle.heartbeat, Duration::from_secs(2));
        assert!(parsed.options.without_wait_active);
        args.push(OsString::from("extra"));
        assert!(parse_arguments(&args).is_err());
    }

    // The device comes last and does not hide the other options.
    #[cfg(target_os = "linux")]
    #[test]
    fn accepts_an_openvino_device_after_the_other_options() {
        let args = |device: &str| {
            ["runtime", "voice", "encoder", "decoder", "1"]
                .into_iter()
                .chain(["--sin-espera-activa", "--openvino", device, "/plugin.so"])
                .map(OsString::from)
                .collect::<Vec<_>>()
        };
        let Ok(parsed) = parse_arguments(&args("gpu")) else {
            panic!("could not parse the device");
        };
        assert!(parsed.options.without_wait_active);
        let device = parsed.accelerator.map(|accelerator| accelerator.device);
        assert_eq!(device, Some(infrastructure_speech::OpenVinoDevice::Gpu));
        assert!(parse_arguments(&args("tpu")).is_err());
    }
}
