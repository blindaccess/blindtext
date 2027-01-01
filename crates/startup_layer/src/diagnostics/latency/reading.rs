//! reading of the raw marks printed by `blindtext diagnostics speak-focus`.
//!
//! recognizes the text format (`marca: etapa=1 nombre=x causa=2 nanos=3`) and the json one (one
//! object per line with `"tipo":"marca"`), and also the line with the callback's audio cuts and
//! late callbacks. the other lines are ignored. the calculation is not here: it belongs to
//! `concurrency::latency`.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io::{self, BufRead};

use super::hits::{Hits, ObjectGroup};
use super::line_fields::field;
use concurrency::Mark;
use infrastructure_audio::CutsAudio;
use messages::speak_focus::{
    TYPE_AUDIO_CUTS, TYPE_AUDIO_POLICY, TYPE_HITS_MIRROR, TYPE_MARK, TYPE_MARKS_LOST,
    TYPE_SPEAK_END,
};

/// the scheduling policy of the audio thread as reported by `speak-focus`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PolicyRead {
    /// the callback managed to publish its policy; otherwise the other fields are not valid.
    pub metric: bool,
    /// name of the policy, as reported by `speak-focus`.
    pub policy: String,
    /// effective priority of the callback thread.
    pub precedence: i64,
    /// the thread has real-time priority (`SCHED_FIFO` or `SCHED_RR`).
    pub time_real: bool,
}

/// what was read from the input.
#[derive(Debug, Default)]
pub struct Reading {
    /// all the marks, in the order they appear.
    pub marks: Vec<Mark>,
    /// name of each stage seen, by stage number.
    pub names: BTreeMap<u8, String>,
    /// the greatest cause of the runs that ended, and of all the marks.
    causes_before: u32,
    last_cause: u32,
    /// marks of voice orders that no key or event asked for: they are of no cause.
    pub unattributed: u64,
    /// marks that the ring reported as lost.
    pub losses: u64,
    /// the audio defects reported by the callback, if the input brings them.
    pub cuts: Option<CutsAudio>,
    /// the different policies of the audio thread, in the order of the runs that bring them.
    pub policies_audio: Vec<PolicyRead>,
    /// low-priority announcements discarded due to loop overload.
    pub discarded_overload: Option<u64>,
    /// mirror hits per toolkit, if the input brings them (f06.037).
    pub hits: Hits,
}

/// reads the whole input, line by line.
///
/// # Errors
/// reading the input fails.
pub fn read_from(input_entry: impl BufRead) -> io::Result<Reading> {
    let mut reading = Reading::default();
    for text_line in input_entry.lines() {
        let text_line = text_line?;
        match type_of(&text_line).as_deref() {
            Some(TYPE_MARK) => note_mark(&mut reading, &text_line)?,
            Some(TYPE_MARKS_LOST) => {
                let losses = number_in(&text_line, "cantidad").unwrap_or(0);
                reading.losses = reading.losses.saturating_add(losses);
            }
            Some(TYPE_AUDIO_CUTS) => note_cuts(&mut reading, &text_line),
            Some(TYPE_HITS_MIRROR) => note_hits(&mut reading, &text_line),
            Some(TYPE_AUDIO_POLICY) => note_policy(&mut reading, &text_line),
            Some(TYPE_SPEAK_END) => note_end(&mut reading, &text_line),
            _ => {}
        }
    }
    Ok(reading)
}

/// closes a run: the next one counts its causes from one, and its discards add up.
fn note_end(reading: &mut Reading, text_line: &str) {
    reading.causes_before = reading.last_cause;
    if let Some(discarded) = number_in::<u64>(text_line, "descartes_sobrecarga") {
        let total = reading.discarded_overload.get_or_insert(0);
        *total = total.saturating_add(discarded);
    }
}

/// records the audio thread's policy. with `medida=no` the line says the callback did not arrive;
/// with `medida=si` it requires the three fields, so as not to invent a policy.
fn note_policy(reading: &mut Reading, text_line: &str) {
    let Some(metric) = boolean(text_line, "medida") else {
        return;
    };
    if !metric {
        add_policy(reading, PolicyRead::default());
        return;
    }
    let (Some(policy), Some(precedence), Some(time_real)) = (
        field(text_line, "politica"),
        number_in::<i64>(text_line, "prioridad"),
        boolean(text_line, "tiempo_real"),
    ) else {
        return;
    };
    let policy = PolicyRead {
        metric,
        policy: policy.into_owned(),
        precedence,
        time_real,
    };
    add_policy(reading, policy);
}

// Several runs may come together, and none of them hides what another one says.
fn add_policy(reading: &mut Reading, policy: PolicyRead) {
    if !reading.policies_audio.contains(&policy) {
        reading.policies_audio.push(policy);
    }
}

/// records an `aciertos_espejo` line; without the four fields it records nothing, so as not to
/// invent a rate.
fn note_hits(reading: &mut Reading, text_line: &str) {
    let (Some(toolkit), Some(origin_state), Some(focuses), Some(zero_round_trips)) = (
        field(text_line, "toolkit"),
        field(text_line, "origen"),
        number_in::<u64>(text_line, "focos"),
        number_in::<u64>(text_line, "cero_viajes"),
    ) else {
        return;
    };
    let object_group = ObjectGroup {
        toolkit: toolkit.into_owned(),
        origin_state: origin_state.into_owned(),
    };
    reading.hits.note(object_group, focuses, zero_round_trips);
}

/// adds the counters of an `audio_cortes` line; if either of the two fields is missing it records
/// nothing, so as not to invent defects or hide them.
fn note_cuts(reading: &mut Reading, text_line: &str) {
    let (Some(subruns), Some(late_items)) = (
        number_in::<u64>(text_line, "subcorridas"),
        number_in::<u64>(text_line, "tardios"),
    ) else {
        return;
    };
    let cuts = reading.cuts.get_or_insert_with(CutsAudio::default);
    cuts.subruns = cuts.subruns.saturating_add(subruns);
    cuts.late_items = cuts.late_items.saturating_add(late_items);
}

fn note_mark(reading: &mut Reading, text_line: &str) -> io::Result<()> {
    let (Some(stage), Some(cause), Some(nanos)) = (
        number_in::<u8>(text_line, "etapa"),
        number_in::<u32>(text_line, "causa"),
        number_in::<u64>(text_line, "nanos"),
    ) else {
        return Ok(());
    };
    let object_name = field(text_line, "nombre").unwrap_or_default();
    reading.names.insert(stage, object_name.into_owned());
    if cause == 0 {
        reading.unattributed += 1;
        return Ok(());
    }
    // each run counts its causes from one, and those of two runs are not the same
    let cause = cause
        .checked_add(reading.causes_before)
        .ok_or(io::ErrorKind::InvalidData)?;
    reading.last_cause = reading.last_cause.max(cause);
    reading.marks.push(Mark {
        stage,
        cause,
        nanos,
    });
    Ok(())
}

/// the line type: what comes before the colon in text, or `"tipo"` in json.
fn type_of(text_line: &str) -> Option<Cow<'_, str>> {
    if text_line.starts_with('{') {
        field(text_line, "tipo")
    } else {
        text_line
            .split_once(':')
            .map(|(value_type, _)| Cow::Borrowed(value_type))
    }
}

fn number_in<T: std::str::FromStr>(text_line: &str, keycode: &str) -> Option<T> {
    field(text_line, keycode)?.parse().ok()
}

/// the boolean of a line: `si` or `no` in text, `true` or `false` in json.
fn boolean(text_line: &str, keycode: &str) -> Option<bool> {
    match &*field(text_line, keycode)? {
        "si" | "true" => Some(true),
        "no" | "false" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    // Two runs in one input count their causes from one, and each cause is another one.
    #[test]
    fn the_causes_of_two_runs_stay_apart() {
        let run = |nanos| {
            format!(
                "marca: etapa=1 nombre=a causa=1 nanos=0\n\
                 marca: etapa=2 nombre=b causa=1 nanos={nanos}\n\
                 hablar_foco_fin: descartes_sobrecarga=1\n"
            )
        };
        let reading = read_from((run(100) + &run(900)).as_bytes()).unwrap();
        let causes: Vec<_> = reading.marks.iter().map(|mark| mark.cause).collect();
        assert_eq!(causes, [1, 1, 2, 2]);
        assert_eq!(reading.discarded_overload, Some(2));
    }

    #[test]
    fn reads_marks_and_losses_from_text_and_ignores_remainder() {
        let input_entry = "listo:\n\
            dicho: causa=1 frase=\"Aceptar, botón\"\n\
            marca: etapa=1 nombre=evento_recibido causa=1 nanos=100\n\
            marca: etapa=2 nombre=foco_resuelto causa=1 nanos=2100\n\
            marcas_perdidas: cantidad=3\n";
        let reading = read_from(input_entry.as_bytes()).unwrap();
        assert_eq!(reading.marks.len(), 2);
        assert_eq!(reading.losses, 3);
        assert_eq!(
            reading.names.get(&2).map(String::as_str),
            Some("foco_resuelto")
        );
        assert_eq!(reading.marks[1].nanos, 2100);
    }

    #[test]
    fn reads_the_same_markers_from_json() {
        let input_entry = "{\"tipo\":\"listo\"}\n\
            {\"tipo\":\"dicho\",\"causa\":1,\"frase\":\"marca etapa=9\"}\n\
            {\"tipo\":\"marca\",\"etapa\":1,\"nombre\":\"evento_recibido\",\"causa\":4,\"nanos\":100}\n\
            {\"tipo\":\"marca\",\"etapa\":2,\"nombre\":\"foco_resuelto\",\"causa\":4,\"nanos\":2100}\n\
            {\"tipo\":\"marcas_perdidas\",\"cantidad\":2}\n";
        let reading = read_from(input_entry.as_bytes()).unwrap();
        assert_eq!(reading.marks.len(), 2);
        assert_eq!(reading.marks[0].cause, 4);
        assert_eq!(reading.marks[1].nanos, 2100);
        assert_eq!(reading.losses, 2);
        assert_eq!(
            reading.names.get(&1).map(String::as_str),
            Some("evento_recibido")
        );
    }

    #[test]
    fn mark_with_malformed_fields_is_discarded() {
        let input_entry = "marca: etapa=x nombre=a causa=1 nanos=1\n\
            marca: etapa=1 nombre=a causa=1\n\
            marca: etapa=300 nombre=a causa=1 nanos=1\n\
            marca: etapa=1 nombre=a causa=1 nanos=1\n";
        let reading = read_from(input_entry.as_bytes()).unwrap();
        assert_eq!(reading.marks.len(), 1);
    }

    #[test]
    fn empty_input_produces_nothing() {
        let reading = read_from("".as_bytes()).unwrap();
        assert_eq!(reading.marks, []);
        assert_eq!(reading.losses, 0);
        assert_eq!(reading.cuts, None);
    }

    #[test]
    fn reads_audio_cutoffs_as_text_and_json() {
        let line = "audio_cortes: subcorridas=2 tardios=1 defecto=si\n";
        let reading = read_from(line.as_bytes()).unwrap();
        assert_eq!(
            reading.cuts,
            Some(CutsAudio {
                subruns: 2,
                late_items: 1,
                ..CutsAudio::default()
            })
        );
        let json = "{\"tipo\":\"audio_cortes\",\"subcorridas\":3,\"tardios\":0,\"defecto\":true}\n";
        let reading = read_from(json.as_bytes()).unwrap();
        assert_eq!(
            reading.cuts,
            Some(CutsAudio {
                subruns: 3,
                late_items: 0,
                ..CutsAudio::default()
            })
        );
    }

    #[test]
    fn incomplete_cut_line_is_ignored() {
        let reading = read_from("audio_cortes: subcorridas=2\n".as_bytes()).unwrap();
        assert_eq!(reading.cuts, None);
    }

    #[test]
    fn reads_thread_policy_from_text_and_json() {
        let line = "audio_politica: medida=si politica=fifo prioridad=20 tiempo_real=si\n";
        let reading = read_from(line.as_bytes()).unwrap();
        assert_eq!(
            reading.policies_audio,
            [PolicyRead {
                metric: true,
                policy: "fifo".to_owned(),
                precedence: 20,
                time_real: true,
            }]
        );
        let json = "{\"tipo\":\"audio_politica\",\"medida\":true,\"politica\":\"other\",\"prioridad\":0,\"tiempo_real\":false}\n";
        let reading = read_from(json.as_bytes()).unwrap();
        assert_eq!(
            reading.policies_audio,
            [PolicyRead {
                metric: true,
                policy: "other".to_owned(),
                precedence: 0,
                time_real: false,
            }]
        );
    }

    #[test]
    fn unmeasured_policy_uses_default() {
        let reading = read_from("audio_politica: medida=no\n".as_bytes()).unwrap();
        assert_eq!(reading.policies_audio, [PolicyRead::default()]);
    }

    #[test]
    fn reads_overload_discards_from_shutdown_line() {
        let line = "hablar_foco_fin: focos=60 descartes_sobrecarga=7 dichos_perdidos=0\n";
        assert_eq!(
            read_from(line.as_bytes()).unwrap().discarded_overload,
            Some(7)
        );
        let json = "{\"tipo\":\"hablar_foco_fin\",\"focos\":60,\"descartes_sobrecarga\":3}\n";
        assert_eq!(
            read_from(json.as_bytes()).unwrap().discarded_overload,
            Some(3)
        );
    }

    #[test]
    fn reads_mirror_hits_as_text_and_json() {
        let lines = "aciertos_espejo: toolkit=GTK origen=toolkit focos=60 cero_viajes=58\n\
            aciertos_espejo: toolkit=GTK origen=toolkit focos=10 cero_viajes=10\n\
            aciertos_espejo: toolkit=GTK focos=5 cero_viajes=5\n";
        let reading = read_from(lines.as_bytes()).unwrap();
        let line_count = reading
            .hits
            .line_count(crate::diagnostics::text_line::Format::TextContent);
        assert_eq!(line_count.len(), 2);
        assert!(line_count[0].contains("focos=70 cero_viajes=68 tasa_por_mil=971"));
        let json = "{\"tipo\":\"aciertos_espejo\",\"toolkit\":\"Qt\",\"origen\":\"aplicacion\",\"focos\":4,\"cero_viajes\":1}\n";
        let reading = read_from(json.as_bytes()).unwrap();
        assert_eq!(
            reading
                .hits
                .line_count(crate::diagnostics::text_line::Format::TextContent)[0],
            "aciertos_espejo: toolkit=Qt origen=aplicacion focos=4 cero_viajes=1 tasa_por_mil=250"
        );
    }

    // A clean run at the end does not hide what the others lost.
    #[test]
    fn orders_without_a_cause_are_only_counted() {
        let marks = |cause: u32, stage: u8, nanos: u64| {
            format!("marca: etapa={stage} nombre=voz causa={cause} nanos={nanos}\n")
        };
        let text = [
            marks(4, 131, 10),
            marks(4, 132, 20),
            "hablar_foco_fin: estado=bien\n".to_owned(),
            marks(0, 131, 30),
            marks(0, 132, 40),
            marks(0, 133, 50),
        ]
        .concat();
        let reading = read_from(text.as_bytes()).unwrap();
        assert_eq!(reading.unattributed, 3);
        let read: Vec<_> = reading.marks.iter().map(|mark| mark.cause).collect();
        assert_eq!(read, [4, 4]);
    }

    #[test]
    fn losses_of_several_runs_add_up() {
        let text = |losses: u64, end: &str| {
            format!("marcas_perdidas: cantidad={losses}\nhablar_foco_fin: {end}\n")
        };
        let json = |losses: u64, end: &str| {
            format!(
                "{{\"tipo\":\"marcas_perdidas\",\"cantidad\":{losses}}}\n\
                 {{\"tipo\":\"hablar_foco_fin\"{end}}}\n"
            )
        };
        let runs = [
            text(3, "descartes_sobrecarga=2")
                + &text(0, "descartes_sobrecarga=0")
                + &text(0, "x=1"),
            json(3, ",\"descartes_sobrecarga\":2") + &json(0, ",\"descartes_sobrecarga\":0"),
        ];
        for run in runs {
            let reading = read_from(run.as_bytes()).unwrap();
            assert_eq!((reading.losses, reading.discarded_overload), (3, Some(2)));
        }
    }

    #[test]
    fn measured_policy_without_fields_is_ignored() {
        let reading = read_from("audio_politica: medida=si politica=fifo\n".as_bytes()).unwrap();
        assert_eq!(reading.policies_audio, []);
    }
}
