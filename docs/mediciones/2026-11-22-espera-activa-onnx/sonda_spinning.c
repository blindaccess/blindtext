#define _POSIX_C_SOURCE 200809L
#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>
#include <string.h>
#include <sys/resource.h>
#include <time.h>
#include "onnxruntime_c_api.h"

enum { LADO = 512, ELEMENTOS = LADO * LADO, REPETICIONES = 12 };

static const OrtApi *api;

static void verificar(OrtStatus *estado) {
    if (estado) {
        fprintf(stderr, "%s\n", api->GetErrorMessage(estado));
        api->ReleaseStatus(estado);
        exit(EXIT_FAILURE);
    }
}

static int64_t microcpu(void) {
    struct rusage uso;
    if (getrusage(RUSAGE_SELF, &uso) != 0) {
        perror("getrusage");
        exit(EXIT_FAILURE);
    }
    return 1000000LL * (uso.ru_utime.tv_sec + uso.ru_stime.tv_sec) +
           uso.ru_utime.tv_usec + uso.ru_stime.tv_usec;
}

static int64_t nanosegundos(void) {
    struct timespec instante;
    if (clock_gettime(CLOCK_MONOTONIC, &instante) != 0) {
        perror("clock_gettime");
        exit(EXIT_FAILURE);
    }
    return 1000000000LL * instante.tv_sec + instante.tv_nsec;
}

static void dormir(long nanosegundos_reposo) {
    const struct timespec espera = {0, nanosegundos_reposo};
    if (nanosleep(&espera, NULL) != 0) {
        perror("nanosleep");
        exit(EXIT_FAILURE);
    }
}

static void medir(OrtSession *sesion, OrtValue *entrada, const char *modo) {
    const char *nombres[] = {"a", "b"};
    const char *salidas[] = {"c"};
    const OrtValue *entradas[] = {entrada, entrada};
    dormir(200000000);
    for (int i = -1; i < REPETICIONES; i++) {
        OrtValue *salida = NULL;
        const int64_t inicio_cpu = microcpu();
        const int64_t inicio = nanosegundos();
        verificar(api->Run(sesion, NULL, nombres, entradas, 2, salidas, 1, &salida));
        const int64_t fin = nanosegundos();
        const int64_t fin_cpu = microcpu();
        dormir(20000000);
        const int64_t cpu_20 = microcpu();
        dormir(180000000);
        const int64_t cpu_200 = microcpu();
        void *datos = NULL;
        verificar(api->GetTensorMutableData(salida, &datos));
        const float *matriz = datos;
        for (size_t posicion = 0; posicion < ELEMENTOS; posicion++) {
            if (matriz[posicion] != (float)LADO) {
                fprintf(stderr, "Salida incorrecta en %zu\n", posicion);
                exit(EXIT_FAILURE);
            }
        }
        api->ReleaseValue(salida);
        if (i >= 0) {
            printf("%s,%d,%lld,%lld,%lld,%lld\n", modo, i,
                   (long long)((fin - inicio) / 1000), (long long)(fin_cpu - inicio_cpu),
                   (long long)(cpu_20 - fin_cpu), (long long)(cpu_200 - cpu_20));
        }
    }
}

int main(int argc, char **argv) {
    const char *privacidad = getenv("ORT_DISABLE_TELEMETRY");
    if (argc != 3 || !privacidad || strcmp(privacidad, "1") != 0) {
        fprintf(stderr, "Uso: ORT_DISABLE_TELEMETRY=1 %s modo matmul.onnx\n", argv[0]);
        return EXIT_FAILURE;
    }
    const char *modo = argv[1];
    const int dedicado = strncmp(modo, "dedicado-", 9) == 0;
    const int sin_spin = strcmp(modo, "global-no-spin") == 0;
    const int con_spin = strcmp(modo, "global-spin") == 0;
    const int clave_no_spin = strcmp(modo, "global-clave-no-spin") == 0;
    const int force = strcmp(modo, "global-force") == 0 || strcmp(modo, "dedicado-force") == 0;
    const int por_defecto = strcmp(modo, "global-default") == 0;
    if (!sin_spin && !con_spin && !clave_no_spin && !force && !por_defecto &&
        strcmp(modo, "dedicado-spin") != 0) {
        fprintf(stderr, "Modo desconocido: %s\n", modo);
        return EXIT_FAILURE;
    }
    const OrtApiBase *base = OrtGetApiBase();
    api = base->GetApi(31);
    if (!api || strcmp(base->GetVersionString(), "1.31.1") != 0) {
        fprintf(stderr, "Se requiere ABI 31 de ONNX Runtime 1.31.1\n");
        return EXIT_FAILURE;
    }
    fprintf(stderr, "%s: %s\n", modo, api->GetBuildInfoString());
    OrtThreadingOptions *hilos = NULL;
    OrtEnv *entorno = NULL;
    verificar(api->CreateThreadingOptions(&hilos));
    verificar(api->SetGlobalIntraOpNumThreads(hilos, dedicado ? 1 : 2));
    verificar(api->SetGlobalInterOpNumThreads(hilos, 1));
    if (!por_defecto) {
        verificar(api->SetGlobalSpinControl(hilos, sin_spin ? 0 : 1));
    }
    verificar(api->CreateEnvWithGlobalThreadPools(ORT_LOGGING_LEVEL_WARNING, "sonda", hilos, &entorno));
    api->ReleaseThreadingOptions(hilos);
    verificar(api->DisableTelemetryEvents(entorno));
    OrtSessionOptions *opciones = NULL;
    verificar(api->CreateSessionOptions(&opciones));
    verificar(api->SetSessionExecutionMode(opciones, ORT_SEQUENTIAL));
    verificar(api->SetSessionGraphOptimizationLevel(opciones, ORT_ENABLE_ALL));
    if (dedicado) {
        verificar(api->SetIntraOpNumThreads(opciones, 2));
        verificar(api->SetInterOpNumThreads(opciones, 1));
        verificar(api->AddSessionConfigEntry(opciones, "session.intra_op.allow_spinning", "1"));
    } else {
        verificar(api->DisablePerSessionThreads(opciones));
    }
    if (clave_no_spin) {
        verificar(api->AddSessionConfigEntry(opciones, "session.intra_op.allow_spinning", "0"));
    }
    if (force) {
        verificar(api->AddSessionConfigEntry(opciones, "session.force_spinning_stop", "1"));
    }
    OrtSession *sesion = NULL;
    verificar(api->CreateSession(entorno, argv[2], opciones, &sesion));
    api->ReleaseSessionOptions(opciones);
    OrtMemoryInfo *memoria = NULL;
    verificar(api->CreateCpuMemoryInfo(OrtArenaAllocator, OrtMemTypeDefault, &memoria));
    static float matriz[ELEMENTOS];
    for (size_t i = 0; i < ELEMENTOS; i++) {
        matriz[i] = 1.0f;
    }
    const int64_t dimensiones[] = {LADO, LADO};
    OrtValue *entrada = NULL;
    verificar(api->CreateTensorWithDataAsOrtValue(memoria, matriz, sizeof(matriz), dimensiones, 2,
                                                 ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT, &entrada));
    medir(sesion, entrada, modo);
    api->ReleaseValue(entrada);
    api->ReleaseMemoryInfo(memoria);
    api->ReleaseSession(sesion);
    api->ReleaseEnv(entorno);
    return EXIT_SUCCESS;
}
