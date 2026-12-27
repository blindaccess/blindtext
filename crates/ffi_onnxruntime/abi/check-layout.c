#include <stddef.h>

#include <onnxruntime_c_api.h>

/* Checks every function that blindtext uses against the official header.
   cc -fsyntax-only -I HEADERS check-layout.c */
#define MEMBERS_ORT(X) \
    X(OrtErrorCode, GetErrorCode, (const OrtStatus*), 1) \
    X(const char*, GetErrorMessage, (const OrtStatus*), 2) \
    X(OrtStatus*, DisableTelemetryEvents, (const OrtEnv*), 6) \
    X(OrtStatus*, CreateSessionFromArray, (const OrtEnv*, const void*, size_t, const OrtSessionOptions*, OrtSession**), 8) \
    X(OrtStatus*, CreateSessionOptions, (OrtSessionOptions**), 10) \
    X(OrtStatus*, SetSessionExecutionMode, (OrtSessionOptions*, ExecutionMode), 13) \
    X(OrtStatus*, SetSessionGraphOptimizationLevel, (OrtSessionOptions*, GraphOptimizationLevel), 23) \
    X(OrtStatus*, SetIntraOpNumThreads, (OrtSessionOptions*, int), 24) \
    X(OrtStatus*, SetInterOpNumThreads, (OrtSessionOptions*, int), 25) \
    X(OrtStatus*, SessionGetInputCount, (const OrtSession*, size_t*), 30) \
    X(OrtStatus*, SessionGetOutputCount, (const OrtSession*, size_t*), 31) \
    X(OrtStatus*, CreateRunOptions, (OrtRunOptions**), 39) \
    X(OrtStatus*, RunOptionsSetTerminate, (OrtRunOptions*), 46) \
    X(void, ReleaseRunOptions, (OrtRunOptions*), 97) \
    X(void, ReleaseEnv, (OrtEnv*), 92) \
    X(void, ReleaseStatus, (OrtStatus*), 93) \
    X(void, ReleaseSession, (OrtSession*), 95) \
    X(void, ReleaseSessionOptions, (OrtSessionOptions*), 100) \
    X(OrtStatus*, CreateEnvWithGlobalThreadPools, (OrtLoggingLevel, const char*, const OrtThreadingOptions*, OrtEnv**), 119) \
    X(OrtStatus*, DisablePerSessionThreads, (OrtSessionOptions*), 120) \
    X(OrtStatus*, CreateThreadingOptions, (OrtThreadingOptions**), 121) \
    X(void, ReleaseThreadingOptions, (OrtThreadingOptions*), 122) \
    X(OrtStatus*, AddSessionConfigEntry, (OrtSessionOptions*, const char*, const char*), 130) \
    X(OrtStatus*, SetGlobalSpinControl, (OrtThreadingOptions*, int), 149) \
    X(OrtStatus*, SetGlobalIntraOpNumThreads, (OrtThreadingOptions*, int), 147) \
    X(OrtStatus*, Run, (OrtSession*, const OrtRunOptions*, const char* const*, const OrtValue* const*, size_t, const char* const*, size_t, OrtValue**), 9) \
    X(OrtStatus*, CreateTensorWithDataAsOrtValue, (const OrtMemoryInfo*, void*, size_t, const int64_t*, size_t, ONNXTensorElementDataType, OrtValue**), 49) \
    X(OrtStatus*, IsTensor, (const OrtValue*, int*), 50) \
    X(OrtStatus*, CreateCpuMemoryInfo, (OrtAllocatorType, OrtMemType, OrtMemoryInfo**), 69) \
    X(void, ReleaseMemoryInfo, (OrtMemoryInfo*), 94) \
    X(void, ReleaseValue, (OrtValue*), 96) \
    X(OrtStatus*, GetTensorMemoryInfo, (const OrtValue*, const OrtMemoryInfo**), 194) \
    X(void, MemoryInfoGetDeviceType, (const OrtMemoryInfo*, OrtMemoryInfoDeviceType*), 225) \
    X(const char*, GetKeyValue, (const OrtKeyValuePairs*, const char*), 297) \
    X(OrtStatus*, RegisterExecutionProviderLibrary, (OrtEnv*, const char*, const ORTCHAR_T*), 301) \
    X(OrtStatus*, UnregisterExecutionProviderLibrary, (OrtEnv*, const char*), 302) \
    X(OrtStatus*, GetEpDevices, (const OrtEnv*, const OrtEpDevice* const**, size_t*), 303) \
    X(OrtStatus*, SessionOptionsAppendExecutionProvider_V2, (OrtSessionOptions*, OrtEnv*, const OrtEpDevice* const*, size_t, const char* const*, const char* const*, size_t), 304) \
    X(const char*, EpDevice_EpName, (const OrtEpDevice*), 312) \
    X(const OrtKeyValuePairs*, EpDevice_EpMetadata, (const OrtEpDevice*), 314) \
    X(OrtDeviceMemoryType, MemoryInfoGetDeviceMemType, (const OrtMemoryInfo*), 321) \
    X(OrtStatus*, GetTensorData, (const OrtValue*, const void**), 378) \
    X(OrtStatus*, GetTensorElementTypeAndShapeDataReference, (const OrtValue*, ONNXTensorElementDataType*, const int64_t**, size_t*), 414) \
    X(OrtStatus*, SetGlobalInterOpNumThreads, (OrtThreadingOptions*, int), 148)

typedef void (ORT_API_CALL *PointerFunction)(void);
typedef const OrtApiBase* (ORT_API_CALL *Input)(void);
typedef const OrtApi* (ORT_API_CALL *FetchApi)(uint32_t);
typedef const char* (ORT_API_CALL *GetVersion)(void);

#define CHECK(R, N, A, P) \
    typedef R (ORT_API_CALL *Signature##N) A; \
    _Static_assert(_Generic(((OrtApi*)0)->N, Signature##N: 1, default: 0), "signature of " #N); \
    _Static_assert(sizeof(Signature##N) == sizeof(PointerFunction), "size of " #N); \
    _Static_assert(offsetof(OrtApi, N) == (P) * sizeof(PointerFunction), "position of " #N);
MEMBERS_ORT(CHECK)
#undef CHECK

_Static_assert(ORT_API_VERSION == 31, "the official ABI 31 header is required");
_Static_assert(sizeof(PointerFunction) == 8, "a 64-bit ABI is required");
_Static_assert(_Generic(((OrtApiBase*)0)->GetApi, FetchApi: 1, default: 0), "signature of GetApi");
_Static_assert(_Generic(((OrtApiBase*)0)->GetVersionString, GetVersion: 1, default: 0),
               "signature of GetVersionString");
_Static_assert(_Generic(&OrtGetApiBase, Input: 1, default: 0), "signature of OrtGetApiBase");
_Static_assert(offsetof(OrtApiBase, GetApi) == 0, "position of GetApi");
_Static_assert(offsetof(OrtApiBase, GetVersionString) == sizeof(PointerFunction),
               "position of GetVersionString");
_Static_assert(ORT_LOGGING_LEVEL_WARNING == 2, "log level");
_Static_assert(ORT_SEQUENTIAL == 0, "sequential execution");
_Static_assert(ORT_ENABLE_ALL == 99, "full optimization");
_Static_assert(OrtArenaAllocator == 1, "arena allocator");
_Static_assert(OrtMemTypeDefault == 0, "default memory");
_Static_assert(OrtMemoryInfoDeviceType_CPU == 0, "CPU device");
_Static_assert(OrtDeviceMemoryType_HOST_ACCESSIBLE == 5, "memory shared with the processor");
_Static_assert(ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT == 1, "f32 type");
_Static_assert(ONNX_TENSOR_ELEMENT_DATA_TYPE_INT64 == 7, "i64 type");
