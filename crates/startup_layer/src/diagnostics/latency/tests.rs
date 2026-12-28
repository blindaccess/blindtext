use super::*;

fn read_from(spoken_text: &str) -> reading::Reading {
    reading::read_from(spoken_text.as_bytes()).unwrap()
}

#[test]
fn missing_markers_is_an_error() {
    let error = calculate(&read_from("listo:\n"), Format::TextContent).err();
    assert!(matches!(error, Some(ErrorLatency::WithoutMarks)));
}

#[test]
fn complete_cause_marks_provide_summary_and_total() {
    let reading = read_from(
        "marca: etapa=1 nombre=a causa=1 nanos=0\n\
         marca: etapa=8 nombre=b causa=1 nanos=500\n",
    );
    let output_result = calculate(&reading, Format::TextContent).unwrap();
    assert_eq!(output_result.complete_items, 1);
    assert_eq!(output_result.line_count.len(), 3);
}

#[test]
fn marks_without_complete_cause_are_reported() {
    let reading = read_from(
        "marca: etapa=1 nombre=a causa=1 nanos=0\n\
         marca: etapa=2 nombre=b causa=2 nanos=500\n",
    );
    let output_result = calculate(&reading, Format::TextContent).unwrap();
    assert_eq!(output_result.complete_items, 0);
    assert_eq!(output_result.line_count.len(), 1);
}

#[test]
fn missing_file_is_a_read_error() {
    let error = open_resource(Some(Path::new("/no/existe/marcas.txt"))).err();
    assert!(error.is_some());
}

#[test]
fn mirror_hits_follow_section_reports() {
    let reading = read_from(
        "marca: etapa=1 nombre=a causa=1 nanos=0\n\
         marca: etapa=8 nombre=b causa=1 nanos=500\n\
         aciertos_espejo: toolkit=GTK origen=toolkit focos=4 cero_viajes=3\n",
    );
    let output_result = calculate(&reading, Format::TextContent).unwrap();
    assert_eq!(output_result.line_count.len(), 5);
    assert!(output_result.line_count[3].starts_with("aciertos_espejo: toolkit=GTK"));
    assert_eq!(
        output_result.line_count[4],
        "aciertos_espejo_total: focos=4 cero_viajes=3 tasa_por_mil=750"
    );
}

#[test]
fn cutoff_resumes_in_its_own_section() {
    let reading = read_from(
        "marca: etapa=1 nombre=a causa=9 nanos=0\n\
         marca: etapa=8 nombre=b causa=9 nanos=500\n\
         marca: etapa=101 nombre=tecla_llegada causa=1 nanos=1000\n\
         marca: etapa=102 nombre=generacion_subida causa=1 nanos=1050\n\
         marca: etapa=103 nombre=primer_cuadro_tras_corte causa=1 nanos=1060\n\
         marca: etapa=101 nombre=tecla_llegada causa=2 nanos=2000\n\
         marca: etapa=102 nombre=generacion_subida causa=2 nanos=2070\n\
         marca: etapa=103 nombre=primer_cuadro_tras_corte causa=2 nanos=2090\n",
    );
    let output_result = calculate(&reading, Format::TextContent).unwrap();
    assert_eq!(output_result.complete_items, 1);
    assert_eq!(output_result.line_count.len(), 7);
    assert!(output_result.line_count[3].starts_with("latencia_corte: completas=2"));
    assert!(
        output_result.line_count[4]
            .starts_with("etapa_corte: desde=tecla_llegada hasta=generacion_subida")
    );
    assert!(output_result.line_count[6].starts_with("corte_total: desde=tecla_llegada"));
}

#[test]
fn echo_resumes_in_its_own_section() {
    let reading = read_from(
        "marca: etapa=1 nombre=a causa=1 nanos=0\n\
         marca: etapa=8 nombre=b causa=1 nanos=500\n\
         marca: etapa=111 nombre=tecla_llegada causa=1 nanos=1000\n\
         marca: etapa=113 nombre=orden_a_voz_eco causa=1 nanos=1100\n\
         marca: etapa=114 nombre=primer_cuadro_audible_eco causa=1 nanos=15000\n",
    );
    let output_result = calculate(&reading, Format::TextContent).unwrap();
    assert_eq!(output_result.complete_items, 1);
    assert_eq!(output_result.complete_echo, 1);
    // summary, segment and total of focus; summary, two segments and total of echo
    assert_eq!(output_result.line_count.len(), 7);
    assert!(output_result.line_count[3].starts_with("latencia_eco: completas=1"));
    assert!(
        output_result.line_count[4]
            .starts_with("etapa_eco: desde=tecla_llegada hasta=orden_a_voz_eco")
    );
    assert!(output_result.line_count[6].starts_with("eco_total: desde=tecla_llegada"));
}

#[test]
fn run_with_cutoffs_is_marked_as_defective() {
    let reading = read_from(
        "marca: etapa=1 nombre=a causa=1 nanos=0\n\
         marca: etapa=8 nombre=b causa=1 nanos=500\n\
         audio_cortes: subcorridas=1 tardios=0 defecto=si\n",
    );
    let output_result = calculate(&reading, Format::TextContent).unwrap();
    assert!(output_result.fallback_default);
    assert_eq!(output_result.line_count.len(), 4);
    assert_eq!(
        output_result.line_count[3],
        "cortes_audio: subcorridas=1 tardios=0 defecto=si"
    );
}

#[test]
fn continuation_and_speech_preserve_echo_and_remain_attributed_to_its_cause() {
    let reading = read_from(
        "marca: etapa=111 nombre=tecla_llegada causa=5 nanos=1000\n\
         marca: etapa=113 nombre=orden_a_voz_eco causa=5 nanos=1100\n\
         marca: etapa=114 nombre=primer_cuadro_audible_eco causa=5 nanos=15000\n\
         marca: etapa=121 nombre=continuacion_encolada causa=5 nanos=2000\n\
         marca: etapa=122 nombre=continuacion_primer_pcm causa=5 nanos=9000\n\
         marca: etapa=131 nombre=voz_orden_tomada causa=5 nanos=1200\n\
         marca: etapa=132 nombre=voz_primer_pcm causa=5 nanos=1900\n\
         marca: etapa=133 nombre=voz_fin causa=5 nanos=8000\n",
    );
    let output_result = calculate(&reading, Format::TextContent).unwrap();
    assert_eq!(output_result.complete_echo, 1);
    let spoken_text = output_result.line_count.join("\n");
    assert!(spoken_text.contains("latencia_continuacion: completas=1"));
    assert!(spoken_text.contains("latencia_voz: completas=1"));
    assert!(spoken_text.contains("voz_total: desde=voz_orden_tomada hasta=voz_fin"));
}

#[test]
fn key_and_its_effect_share_the_same_output_cause() {
    let reading = read_from(
        "marca: etapa=101 nombre=tecla_llegada causa=4 nanos=1000\n\
         marca: etapa=102 nombre=generacion_subida causa=4 nanos=1050\n\
         marca: etapa=1 nombre=evento_recibido causa=4 nanos=6000\n\
         marca: etapa=8 nombre=primer_cuadro_audible causa=4 nanos=19000\n",
    );
    let output_result = calculate(&reading, Format::TextContent).unwrap();
    let spoken_text = output_result.line_count.join("\n");
    assert!(spoken_text.contains("origen_tecla: hasta=evento_recibido causas=1 p50_ns=5000"));
    assert!(
        spoken_text.contains("origen_tecla: hasta=primer_cuadro_audible causas=1 p50_ns=18000")
    );
}

// Marks of the start alone, or without the first sound, never give an end-to-end total.
#[test]
fn a_path_without_its_ends_has_no_total() {
    for marks in [
        "marca: etapa=1 nombre=a causa=1 nanos=0\n",
        "marca: etapa=1 nombre=a causa=1 nanos=0\nmarca: etapa=2 nombre=b causa=1 nanos=5\n",
        "marca: etapa=111 nombre=a causa=1 nanos=0\n",
    ] {
        let output = calculate(&read_from(marks), Format::TextContent).unwrap();
        assert!(missing_causes(&output), "{marks}");
        assert_eq!(output.line_count.len(), 1, "{marks}");
    }
}

// The counters of the run are not lost when it has no focus.
#[test]
fn general_figures_go_out_without_focus_marks() {
    let reading = read_from(
        "marca: etapa=111 nombre=a causa=1 nanos=0\n\
         marca: etapa=114 nombre=b causa=1 nanos=5\n\
         audio_cortes: subcorridas=1 tardios=0 defecto=si\n\
         hablar_foco_fin: descartes_sobrecarga=7\n",
    );
    let output = calculate(&reading, Format::TextContent).unwrap();
    let text = output.line_count.join("\n");
    assert_eq!(text.matches("cortes_audio: subcorridas=1").count(), 1);
    assert!(text.contains("sobrecarga: descartes=7"), "{text}");
}

// Two large counters still give the right rate.
#[test]
fn the_hit_rate_does_not_saturate() {
    let reading = read_from(
        "marca: etapa=1 nombre=a causa=1 nanos=0\n\
         aciertos_espejo: toolkit=GTK origen=toolkit focos=100000000000000000 \
         cero_viajes=100000000000000000\n",
    );
    let output = calculate(&reading, Format::TextContent).unwrap();
    let rates = output.line_count.iter();
    assert_eq!(
        rates
            .filter(|line| line.ends_with("tasa_por_mil=1000"))
            .count(),
        2
    );
}

// The last cause that a run can name never joins the causes of the next one.
#[test]
fn a_cause_beyond_the_counter_is_a_read_error() {
    let marks = "marca: etapa=1 nombre=a causa=4294967295 nanos=0\n\
                 hablar_foco_fin: descartes_sobrecarga=0\n\
                 marca: etapa=8 nombre=b causa=1 nanos=9\n";
    assert!(reading::read_from(marks.as_bytes()).is_err());
}
