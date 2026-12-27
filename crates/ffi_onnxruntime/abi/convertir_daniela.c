/* Convierte los grafos de transmisión de Daniela High para un ensayo local. */

#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <onnxruntime_c_api.h>

_Static_assert(ORT_API_VERSION == 31, "se requieren las cabeceras de ONNX Runtime ABI 31");
_Static_assert(sizeof(void*) == 8, "se requiere un entorno de 64 bits");

typedef const OrtApiBase* (ORT_API_CALL *InputOrt)(void);

typedef struct MethodSignature {
    size_t quantity;
    const char* entries[3];
    const char* output_result;
} MethodSignature;

static const MethodSignature ENCODER = {3, {"input", "input_lengths", "scales"}, "z"};
static const MethodSignature DECODER = {1, {"z"}, "output"};

static void require(int condition, const char* correspondence) {
    if (!condition) {
        fprintf(stderr, "%s\n", correspondence);
        exit(EXIT_FAILURE);
    }
}

static void inspect_state(const OrtApi* api, OrtStatus* current_status, const char* operation) {
    if (current_status != NULL) {
        fprintf(stderr, "%s: %s\n", operation, api->GetErrorMessage(current_status));
        api->ReleaseStatus(current_status);
        exit(EXIT_FAILURE);
    }
}

#define VALIDATE(api, operation) inspect_state(api, (api)->operation, #operation)

static const OrtApi* load_api(void* library) {
    void* symbol = dlsym(library, "OrtGetApiBase");
    require(symbol != NULL, "Falta OrtGetApiBase en la biblioteca indicada.");
    _Static_assert(sizeof(InputOrt) == sizeof(void*), "tamaño de puntero de función");
    InputOrt input_entry;
    memcpy(&input_entry, &symbol, sizeof input_entry);
    const OrtApiBase* base = input_entry();
    require(base != NULL && strcmp(base->GetVersionString(), "1.31.1") == 0,
           "Se requiere ONNX Runtime 1.31.1.");
    const OrtApi* api = base->GetApi(ORT_API_VERSION);
    require(api != NULL, "ONNX Runtime rechazó la ABI 31.");
    return api;
}

static void check_signature(const OrtApi* api, const OrtSession* session, const MethodSignature* signature) {
    size_t entries = 0;
    size_t outputs = 0;
    VALIDATE(api, SessionGetInputCount(session, &entries));
    VALIDATE(api, SessionGetOutputCount(session, &outputs));
    require(entries == signature->quantity && outputs == 1,
           "Cantidad de entradas o salidas incompatible con el grafo de Daniela.");

    OrtAllocator* allocator = NULL;
    VALIDATE(api, GetAllocatorWithDefaultOptions(&allocator));
    for (size_t item_index = 0; item_index < entries; ++item_index) {
        char* object_name = NULL;
        VALIDATE(api, SessionGetInputName(session, item_index, allocator, &object_name));
        int coincides = strcmp(object_name, signature->entries[item_index]) == 0;
        VALIDATE(api, AllocatorFree(allocator, object_name));
        require(coincides, "Nombre de entrada incompatible con el grafo de Daniela.");
    }

    char* object_name = NULL;
    VALIDATE(api, SessionGetOutputName(session, 0, allocator, &object_name));
    int coincides = strcmp(object_name, signature->output_result) == 0;
    VALIDATE(api, AllocatorFree(allocator, object_name));
    require(coincides, "Nombre de salida incompatible con el grafo de Daniela.");
}

static OrtSessionOptions* options_common(const OrtApi* api) {
    OrtSessionOptions* options = NULL;
    VALIDATE(api, CreateSessionOptions(&options));
    VALIDATE(api, SetSessionExecutionMode(options, ORT_SEQUENTIAL));
    VALIDATE(api, SetIntraOpNumThreads(options, 2));
    VALIDATE(api, SetInterOpNumThreads(options, 1));
    VALIDATE(api, AddSessionConfigEntry(options, "session.disable_prepacking", "1"));
    return options;
}

static void validate_model(const OrtApi* api, OrtEnv* environment, const char* file_path,
                             OrtSessionOptions* options, const MethodSignature* signature) {
    OrtSession* session = NULL;
    fprintf(stderr, "Comprobando %s\n", file_path);
    VALIDATE(api, CreateSession(environment, file_path, options, &session));
    check_signature(api, session, signature);
    api->ReleaseSession(session);
}

static void transform(const OrtApi* api, OrtEnv* environment, const MethodSignature* signature,
                      const char* onnx, const char* ort) {
    OrtSessionOptions* write_operation = options_common(api);
    VALIDATE(api, SetSessionGraphOptimizationLevel(write_operation, ORT_ENABLE_EXTENDED));
    VALIDATE(api, AddSessionConfigEntry(write_operation, "session.load_model_format", "ONNX"));
    VALIDATE(api, AddSessionConfigEntry(write_operation, "session.save_model_format", "ORT"));
    VALIDATE(api, SetOptimizedModelFilePath(write_operation, ort));
    validate_model(api, environment, onnx, write_operation, signature);
    api->ReleaseSessionOptions(write_operation);

    OrtSessionOptions* reading = options_common(api);
    VALIDATE(api, SetSessionGraphOptimizationLevel(reading, ORT_DISABLE_ALL));
    VALIDATE(api, AddSessionConfigEntry(reading, "session.load_model_format", "ORT"));
    validate_model(api, environment, ort, reading, signature);
    api->ReleaseSessionOptions(reading);
}

int main(int argc, char** argv) {
    require(argc == 6,
           "Uso interno: biblioteca codificador.onnx codificador.ort decodificador.onnx decodificador.ort");
    const char* telemetry = getenv("ORT_DISABLE_TELEMETRY");
    require(telemetry != NULL && strcmp(telemetry, "1") == 0, "Fijá ORT_DISABLE_TELEMETRY=1.");
    void* library = dlopen(argv[1], RTLD_NOW | RTLD_LOCAL);
    require(library != NULL, dlerror());
    const OrtApi* api = load_api(library);

    OrtEnv* environment = NULL;
    VALIDATE(api, CreateEnv(ORT_LOGGING_LEVEL_WARNING, "convertir-daniela", &environment));
    VALIDATE(api, DisableTelemetryEvents(environment));
    transform(api, environment, &ENCODER, argv[2], argv[3]);
    transform(api, environment, &DECODER, argv[4], argv[5]);
    api->ReleaseEnv(environment);
    require(dlclose(library) == 0, "No se pudo cerrar la biblioteca de ONNX Runtime.");
    return EXIT_SUCCESS;
}
