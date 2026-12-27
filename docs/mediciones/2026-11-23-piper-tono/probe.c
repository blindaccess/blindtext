#define _POSIX_C_SOURCE 200809L
#include "onnxruntime_c_api.h"
#include "rubberband/rubberband-c.h"
#include <assert.h>
#include <dlfcn.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

enum { RATE = 22050, BLOCK = 256, REPS = 50 };
typedef struct { float *samples; size_t count; OrtValue *owner; } Pcm;
typedef struct {
    size_t count, first_input, peak_available;
    double first_ms;
    unsigned pad, delay;
} Result;

static const OrtApi *api;
static double now_ms(void) {
    struct timespec now;
    if (clock_gettime(CLOCK_MONOTONIC, &now) != 0) {
        perror("clock_gettime");
        exit(EXIT_FAILURE);
    }
    return (double)now.tv_sec * 1e3 + (double)now.tv_nsec / 1e6;
}

static void check(OrtStatus *status) {
    if (!status) return;
    fprintf(stderr, "%s\n", api->GetErrorMessage(status));
    exit(1);
}

static void contract(OrtSession *session, int output) {
    size_t count;
    OrtAllocator *alloc;
    check(api->GetAllocatorWithDefaultOptions(&alloc));
    check(output ? api->SessionGetOutputCount(session, &count)
                 : api->SessionGetInputCount(session, &count));
    for (size_t i = 0; i < count; ++i) {
        char *name;
        OrtTypeInfo *info;
        const OrtTensorTypeAndShapeInfo *tensor;
        int64_t dims[8];
        size_t nd;
        ONNXTensorElementDataType type;
        check(output ? api->SessionGetOutputName(session, i, alloc, &name)
                     : api->SessionGetInputName(session, i, alloc, &name));
        check(output ? api->SessionGetOutputTypeInfo(session, i, &info)
                     : api->SessionGetInputTypeInfo(session, i, &info));
        check(api->CastTypeInfoToTensorInfo(info, &tensor));
        check(api->GetTensorElementType(tensor, &type));
        check(api->GetDimensionsCount(tensor, &nd));
        assert(nd <= 8);
        check(api->GetDimensions(tensor, dims, nd));
        printf("%s %s %s [", output ? "output" : "input", name,
               type == ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT ? "f32" : "i64");
        for (size_t d = 0; d < nd; ++d) printf("%s%lld", d ? "," : "", (long long)dims[d]);
        puts("]");
        alloc->Free(alloc, name);
        api->ReleaseTypeInfo(info);
    }
}

static Pcm daniela(OrtSession *encoder, OrtSession *decoder, int64_t *ids, size_t count) {
    int64_t dims_input[] = {1, count}, dims_len[] = {1}, dims_scale[] = {3}, length = count;
    float scales[] = {.667f, 1.f, .8f};
    const char *entries[] = {"input", "input_lengths", "scales"}, *latent[] = {"z"}, *pcm[] = {"output"};
    OrtValue *input[3], *z, *audio;
    OrtMemoryInfo *mem;
    OrtTensorTypeAndShapeInfo *shape;
    check(api->CreateCpuMemoryInfo(OrtArenaAllocator, OrtMemTypeDefault, &mem));
    check(api->CreateTensorWithDataAsOrtValue(mem, ids, count * sizeof(*ids), dims_input, 2, ONNX_TENSOR_ELEMENT_DATA_TYPE_INT64, &input[0]));
    check(api->CreateTensorWithDataAsOrtValue(mem, &length, sizeof(length), dims_len, 1, ONNX_TENSOR_ELEMENT_DATA_TYPE_INT64, &input[1]));
    check(api->CreateTensorWithDataAsOrtValue(mem, scales, sizeof(scales), dims_scale, 1, ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT, &input[2]));
    z = audio = NULL;
    check(api->Run(encoder, NULL, entries, (const OrtValue *const *)input, 3, latent, 1, &z));
    check(api->Run(decoder, NULL, latent, (const OrtValue *const *)&z, 1, pcm, 1, &audio));
    Pcm result = {.owner = audio};
    check(api->GetTensorTypeAndShape(audio, &shape));
    check(api->GetTensorShapeElementCount(shape, &result.count));
    check(api->GetTensorMutableData(audio, (void **)&result.samples));
    api->ReleaseTensorTypeAndShapeInfo(shape);
    api->ReleaseValue(z);
    for (size_t i = 0; i < 3; ++i) api->ReleaseValue(input[i]);
    api->ReleaseMemoryInfo(mem);
    return result;
}

static RubberBandState new_state(double ratio, double pitch) {
    RubberBandState state = rubberband_new(RATE, 1,
        RubberBandOptionProcessRealTime | RubberBandOptionEngineFaster |
        RubberBandOptionWindowShort | RubberBandOptionThreadingNever,
        ratio, pitch);
    assert(state && rubberband_get_engine_version(state) == 2);
    rubberband_set_max_process_size(state, BLOCK);
    return state;
}

static void consume(RubberBandState state, Result *result, float *output, size_t capacity,
                    size_t *remaining_delay, size_t fed, double start) {
    int ready;
    float block[BLOCK];
    while ((ready = rubberband_available(state)) > 0) {
        if ((size_t)ready > result->peak_available) result->peak_available = ready;
        float *channels[] = {block};
        const size_t max = ready > BLOCK ? BLOCK : ready;
        const size_t got = rubberband_retrieve(state, channels, max);
        assert(got > 0 && got <= max);
        size_t skip = got < *remaining_delay ? got : *remaining_delay;
        *remaining_delay -= skip;
        assert(result->count + got - skip <= capacity);
        for (size_t i = skip; i < got; ++i) {
            assert(isfinite(block[i]));
            if (!result->first_input && fabsf(block[i]) >= 0.001f) {
                result->first_input = fed;
                result->first_ms = now_ms() - start;
            }
            output[result->count++] = block[i];
        }
    }
}

static Result stretch(RubberBandState state, const float *input, size_t count,
                      float *out, size_t capacity) {
    Result result = {0};
    result.pad = rubberband_get_preferred_start_pad(state);
    result.delay = rubberband_get_start_delay(state);
    size_t drop = result.delay;
    const float zeros[BLOCK] = {0};
    const float *channels[1];
    const double start = now_ms();
    for (size_t pad = result.pad; pad;) {
        unsigned chunk = pad > BLOCK ? BLOCK : (unsigned)pad;
        channels[0] = zeros;
        rubberband_process(state, channels, chunk, 0);
        consume(state, &result, out, capacity, &drop, 0, start);
        pad -= chunk;
    }
    for (size_t cursor = 0; cursor < count;) {
        const unsigned chunk = count - cursor > BLOCK ? BLOCK : (unsigned)(count - cursor);
        channels[0] = input + cursor;
        cursor += chunk;
        rubberband_process(state, channels, chunk, cursor == count);
        consume(state, &result, out, capacity, &drop, cursor, start);
    }
    assert(rubberband_available(state) == -1);
    return result;
}

static int compare(const void *a, const void *b) {
    const double x = *(const double *)a, y = *(const double *)b;
    return (x > y) - (x < y);
}

static double frequency(const float *audio, size_t count, int speech) {
    double fq[128];
    size_t found = 0;
    for (size_t off = 0; off + 768 < count && found < 128; off += 384) {
        const float *x = audio + off;
        double ac[161] = {0};
        for (int lag = 36; lag <= 160; ++lag) {
            double prod = 0, e0 = 0, e1 = 0;
            for (int n = 0; n < 608; ++n) {
                const double a = x[n], b = x[n + lag];
                prod += a * b; e0 += a * a; e1 += b * b;
            }
            if (e0 > .006 && e1 > .006) ac[lag] = prod / sqrt(e0 * e1);
        }
        double best = 0.;
        for (int lag = 37; lag < 160; ++lag)
            if (ac[lag] > ac[lag - 1] && ac[lag] >= ac[lag + 1] && ac[lag] > best) best = ac[lag];
        if (best < (speech ? .72 : .90)) continue;
        for (int lag = 37; lag < 160; ++lag) {
            if (ac[lag] <= ac[lag - 1] || ac[lag] < ac[lag + 1] || ac[lag] < best * .93) continue;
            const double d = (ac[lag - 1] - ac[lag + 1]) / (2 * (ac[lag - 1] - 2 * ac[lag] + ac[lag + 1]));
            fq[found++] = RATE / (lag + d);
            break;
        }
    }
    if (!found) return NAN;
    qsort(fq, found, sizeof(*fq), compare);
    return fq[found / 2];
}

static void benchmark(const char *label, Pcm pcm, int speech) {
    const double pitches[] = {1., 1.25, 1.};
    const double ratios[] = {1., 1., 1.5};
    const char *names[] = {"bypass", "pitch", "stretch"};
    const size_t capacity = pcm.count * 2 + 8192;
    float *out = malloc(capacity * sizeof(*out));
    assert(out);
    for (size_t profile = 0; profile < 3; ++profile) {
        Result result = {.count = pcm.count};
        if (!profile) {
            for (size_t i = 0; i < pcm.count; ++i) {
                if (fabsf(pcm.samples[i]) < 0.001f) continue;
                result.first_input = ((i / BLOCK) + 1) * BLOCK;
                if (result.first_input > pcm.count) result.first_input = pcm.count;
                break;
            }
        }
        double opens[REPS], first[REPS];
        const float *samples = pcm.samples;
        for (size_t rep = 0; rep < REPS; ++rep) {
            if (!profile) { opens[rep] = first[rep] = 0.; continue; }
            const double start = now_ms();
            RubberBandState state = new_state(ratios[profile], pitches[profile]);
            opens[rep] = now_ms() - start;
            result = stretch(state, pcm.samples, pcm.count, out, capacity);
            first[rep] = result.first_ms;
            rubberband_delete(state);
            samples = out;
        }
        qsort(opens, REPS, sizeof(*opens), compare);
        qsort(first, REPS, sizeof(*first), compare);
        const size_t goal = (size_t)llround(pcm.count * ratios[profile]);
        const size_t kept = result.count < goal ? result.count : goal;
        assert(kept == goal);
        printf("%s,%s,input=%zu,natural_output=%zu,goal=%zu,kept=%zu,freq=%.2f,pad=%u,delay=%u,first_input=%zu,peak_ready=%zu,create_ms_p50=%.4f,p95=%.4f,dsp_first_ms_p50=%.4f,p95=%.4f\n",
               label, names[profile], pcm.count, result.count, goal, kept, frequency(samples, kept, speech),
               result.pad, result.delay, result.first_input, result.peak_available,
               opens[REPS/2], opens[47], first[REPS/2], first[47]);
    }
    free(out);
}

static void cancel(const float *old, Pcm next) {
    const size_t capacity = next.count * 2 + 8192;
    float *after = malloc(capacity * sizeof(*after));
    float *clean = malloc(capacity * sizeof(*clean));
    assert(after && clean);
    RubberBandState state = new_state(1., 1.25);
    for (size_t off = 0; off < 4096; off += BLOCK) {
        const float *channels[] = {old + off};
        rubberband_process(state, channels, BLOCK, 0);
    }
    const int discarded = rubberband_available(state);
    assert(discarded > 0);
    const double start = now_ms();
    rubberband_reset(state);
    const double reset_ms = now_ms() - start;
    Result a = stretch(state, next.samples, next.count, after, capacity);
    rubberband_delete(state);
    state = new_state(1., 1.25);
    Result b = stretch(state, next.samples, next.count, clean, capacity);
    rubberband_delete(state);
    assert(a.count == b.count && memcmp(after, clean, a.count * sizeof(float)) == 0);
    printf("cancel: abandoned_ready=%d, reset_ms=%.4f, next=%zu, bitwise_equal_to_fresh=yes\n", discarded, reset_ms, a.count);
    free(after);
    free(clean);
}

int main(int argc, char **argv) {
    assert(argc >= 5);
    const double load = now_ms();
    void *lib = dlopen(argv[1], RTLD_NOW | RTLD_LOCAL);
    assert(lib);
    const OrtApiBase *(*base)(void) = (const OrtApiBase *(*)(void))dlsym(lib, "OrtGetApiBase");
    assert(base);
    api = base()->GetApi(ORT_API_VERSION);
    assert(api);
    OrtEnv *env;
    OrtSessionOptions *opts;
    OrtSession *encoder, *decoder;
    check(api->CreateEnv(ORT_LOGGING_LEVEL_WARNING, "dsp", &env));
    check(api->DisableTelemetryEvents(env));
    check(api->CreateSessionOptions(&opts));
    check(api->SetIntraOpNumThreads(opts, 2));
    check(api->CreateSession(env, argv[2], opts, &encoder));
    check(api->CreateSession(env, argv[3], opts, &decoder));
    printf("ORT=%s load_both_ms=%.3f\n", base()->GetVersionString(), now_ms() - load);
    puts("encoder:");
    contract(encoder, 0); contract(encoder, 1);
    puts("decoder:");
    contract(decoder, 0); contract(decoder, 1);
    int64_t *ids = calloc((size_t)argc - 4, sizeof(*ids));
    assert(ids);
    for (int i = 4; i < argc; ++i) ids[i - 4] = strtoll(argv[i], NULL, 10);
    Pcm speech = daniela(encoder, decoder, ids, argc - 4);
    float *tone = malloc(RATE * sizeof(*tone));
    assert(tone);
    for (size_t i = 0; i < RATE; ++i) tone[i] = (float)(.4 * sin(6.283185307179586 * 220 * i / RATE));
    benchmark("tone_220", (Pcm){.samples = tone, .count = RATE}, 0);
    benchmark("daniela", speech, 1);
    cancel(tone, speech);
    free(ids); free(tone);
    api->ReleaseValue(speech.owner);
    api->ReleaseSession(decoder); api->ReleaseSession(encoder);
    api->ReleaseSessionOptions(opts);
    api->ReleaseEnv(env);
    dlclose(lib);
}
