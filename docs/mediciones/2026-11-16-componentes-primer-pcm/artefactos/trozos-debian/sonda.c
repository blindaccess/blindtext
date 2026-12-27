#define _POSIX_C_SOURCE 200809L
#include <espeak-ng/espeak_ng.h>
#include <espeak-ng/speak_lib.h>
#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

typedef struct {
    uint64_t callbacks, positivos, ceros, muestras;
    uint64_t indice_senal, primer_bloque;
    uint64_t primer_cb_positivo, primer_cb_senal;
    uint64_t primer_cb_positivo_ns, primer_cb_senal_ns;
    uint64_t inicio_wall_ns, fin_wall_ns, wall_ns;
    uint64_t inicio_cpu_ns, fin_cpu_ns, cpu_ns;
    int tiene_primer_cb_positivo, tiene_primer_cb_senal;
    int tiene_senal, error_reloj;
} medidas_t;

static medidas_t m;
static uint64_t indice_global;
static const char frase[] = "prueba de voz del lector de pantalla";

static int reloj_ns(clockid_t reloj, uint64_t *salida) {
    struct timespec t;
    if (clock_gettime(reloj, &t) != 0) return -1;
    *salida = (uint64_t)t.tv_sec * UINT64_C(1000000000) + (uint64_t)t.tv_nsec;
    return 0;
}

static void reset_medidas(void) {
    memset(&m, 0, sizeof(m));
    indice_global = 0;
}

static int callback(short *wav, int cantidad, espeak_EVENT *eventos) {
    uint64_t ahora = 0;
    (void)eventos;
    m.callbacks++;
    if (cantidad <= 0 || wav == NULL) {
        m.ceros++;
        return 0;
    }
    m.positivos++;
    if (!m.tiene_primer_cb_positivo) {
        m.primer_cb_positivo = m.callbacks;
        if (reloj_ns(CLOCK_MONOTONIC, &ahora) != 0) m.error_reloj = 1;
        else {
            m.primer_cb_positivo_ns = ahora;
            m.tiene_primer_cb_positivo = 1;
        }
        m.primer_bloque = (uint64_t)cantidad;
    }
    for (int i = 0; i < cantidad; i++) {
        if (wav[i] != 0 && !m.tiene_senal) {
            m.tiene_senal = 1;
            m.primer_cb_senal = m.callbacks;
            m.indice_senal = indice_global + (uint64_t)i;
            if (reloj_ns(CLOCK_MONOTONIC, &ahora) != 0) m.error_reloj = 1;
            else {
                m.primer_cb_senal_ns = ahora;
                m.tiene_primer_cb_senal = 1;
            }
        }
    }
    m.muestras += (uint64_t)cantidad;
    indice_global += (uint64_t)cantidad;
    return 0;
}

static void fila(const char *fase, int n, int status) {
    uint64_t delta_cb = 0;
    uint64_t delta_signal = 0;
    if (m.tiene_primer_cb_positivo) {
        if (m.primer_cb_positivo_ns >= m.inicio_wall_ns)
            delta_cb = m.primer_cb_positivo_ns - m.inicio_wall_ns;
        else m.error_reloj = 1;
    }
    if (m.tiene_primer_cb_senal) {
        if (m.primer_cb_senal_ns >= m.inicio_wall_ns)
            delta_signal = m.primer_cb_senal_ns - m.inicio_wall_ns;
        else m.error_reloj = 1;
    }
    printf("ROW,%s,%d,%d,%" PRIu64 ",%" PRIu64 ",%" PRIu64
           ",%" PRIu64 ",%" PRIu64 ",%" PRIu64 ",%" PRIu64
           ",%" PRIu64 ",%" PRIu64 ",%" PRIu64 ",%" PRIu64
           ",%" PRIu64 ",%" PRIu64 ",%" PRIu64 ",%" PRIu64
           ",%" PRIu64 ",%d,%d\n",
           fase, n, status, m.inicio_wall_ns, m.fin_wall_ns, m.wall_ns,
           m.inicio_cpu_ns, m.fin_cpu_ns, m.cpu_ns, m.callbacks,
           m.positivos, m.ceros, m.primer_bloque, m.primer_cb_positivo,
           m.primer_cb_senal, delta_cb, delta_signal, m.muestras,
           m.indice_senal, m.tiene_senal, m.error_reloj);
}

static int synth(const char *fase, int n, const char *texto) {
    reset_medidas();
    if (reloj_ns(CLOCK_MONOTONIC, &m.inicio_wall_ns) != 0) m.error_reloj = 1;
    if (reloj_ns(CLOCK_THREAD_CPUTIME_ID, &m.inicio_cpu_ns) != 0) m.error_reloj = 1;
    int status = (int)espeak_ng_Synthesize(
        texto, strlen(texto) + 1, 0, POS_CHARACTER, 0,
        espeakCHARS_UTF8, NULL, NULL);
    if (reloj_ns(CLOCK_THREAD_CPUTIME_ID, &m.fin_cpu_ns) != 0) m.error_reloj = 1;
    if (reloj_ns(CLOCK_MONOTONIC, &m.fin_wall_ns) != 0) m.error_reloj = 1;
    if (m.fin_wall_ns >= m.inicio_wall_ns) m.wall_ns = m.fin_wall_ns - m.inicio_wall_ns;
    else m.error_reloj = 1;
    if (m.fin_cpu_ns >= m.inicio_cpu_ns) m.cpu_ns = m.fin_cpu_ns - m.inicio_cpu_ns;
    else m.error_reloj = 1;
    fila(fase, n, status);
    return status;
}

static int cerrar(int status) {
    espeak_SetSynthCallback(NULL);
    espeak_ng_STATUS term = espeak_ng_Terminate();
    printf("META,terminate_status,%d\n", (int)term);
    return status == 0 && term == ENS_OK ? 0 : 14;
}

int main(int argc, char **argv) {
    if (argc != 2) return 64;
    char *end = NULL;
    long ms = strtol(argv[1], &end, 10);
    if (!end || *end || (ms != 10 && ms != 20 && ms != 60 && ms != 120)) return 64;
    espeak_ng_InitializePath(NULL);
    espeak_ng_ERROR_CONTEXT ctx = NULL;
    espeak_ng_STATUS init = espeak_ng_Initialize(&ctx);
    espeak_ng_ClearErrorContext(&ctx);
    printf("META,abi_target,1.52.0\nMETA,initialize_status,%d\n", (int)init);
    if (init != ENS_OK) return cerrar(10);
    espeak_ng_STATUS out = espeak_ng_InitializeOutput(
        ENOUTPUT_MODE_SYNCHRONOUS, (int)ms, NULL);
    espeak_SetSynthCallback(callback);
    espeak_ng_STATUS voice = espeak_ng_SetVoiceByName("es-419");
    espeak_ng_STATUS rate = espeak_ng_SetParameter(espeakRATE, 175, 0);
    espeak_ng_STATUS pitch = espeak_ng_SetParameter(espeakPITCH, 50, 0);
    espeak_ng_STATUS volume = espeak_ng_SetParameter(espeakVOLUME, 100, 0);
    int freq = espeak_ng_GetSampleRate();
    const espeak_VOICE *v = espeak_GetCurrentVoice();
    const char *data_path = NULL;
    const char *version = espeak_Info(&data_path);
    printf("META,output_status,%d\nMETA,voice_status,%d\nMETA,rate_status,%d\n"
           "META,pitch_status,%d\nMETA,volume_status,%d\nMETA,frequency,%d\n"
           "META,voice_name,%s\nMETA,voice_identifier,%s\nMETA,version,%s\n",
           (int)out, (int)voice, (int)rate, (int)pitch, (int)volume, freq,
           v && v->name ? v->name : "", v && v->identifier ? v->identifier : "",
           version ? version : "unknown");
    if (out != ENS_OK || voice != ENS_OK || rate != ENS_OK || pitch != ENS_OK
        || volume != ENS_OK || freq <= 0) return cerrar(11);
    puts("HEADER,phase,index,status,wall_start_ns,wall_end_ns,wall_ns,cpu_start_ns,cpu_end_ns,cpu_ns,callback_count,positive_count,zero_count,first_block_samples,first_positive_callback,first_signal_callback,first_positive_delta_ns,first_signal_delta_ns,total_samples,global_signal_sample,has_signal,clock_error");
    int gs = synth("guard", 0, "a");
    int guard = m.positivos > 0 && m.tiene_senal;
    printf("META,guard_signal,%d\n", guard);
    if (gs != ENS_OK || !guard || m.error_reloj) return cerrar(12);
    int rc = 0;
    for (int i = 0; i < 25 && rc == 0; i++) {
        const char *fase = i == 0 ? "initial" : (i < 5 ? "warm" : "measure");
        rc = synth(fase, i, frase);
        if (m.error_reloj && rc == 0) rc = 15;
    }
    return cerrar(rc == ENS_OK ? 0 : 13);
}
