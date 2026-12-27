// ONNX Runtime that forwards every call and turns on the profile of each session.
// Build: cc -shared -fPIC -I ~/ort-cabeceras profiled-runtime.c -o profiled-runtime.so
// Use: PROFILED_RUNTIME names the real library and PROFILE_PREFIX the start of each output file.
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include "onnxruntime_c_api.h"

static const OrtApi *real;
static OrtApi profiled;
static OrtApiBase base;
static const OrtApiBase *real_base;

// Copy the caller's options, because they arrive as read only.
static OrtStatusPtr ORT_API_CALL create(const OrtEnv *env, const void *model, size_t length,
    const OrtSessionOptions *options, OrtSession **session) NO_EXCEPTION {
  static int number;
  char prefix[512];
  snprintf(prefix, sizeof prefix, "%s-%d", getenv("PROFILE_PREFIX"), number++);
  OrtSessionOptions *copy = NULL;
  OrtStatusPtr status = real->CloneSessionOptions(options, &copy);
  if (status == NULL) status = real->EnableProfiling(copy, prefix);
  if (status == NULL) status = real->CreateSessionFromArray(env, model, length, copy, session);
  if (copy != NULL) real->ReleaseSessionOptions(copy);
  return status;
}

static const OrtApi *ORT_API_CALL get_api(uint32_t version) NO_EXCEPTION {
  real = real_base->GetApi(version);
  if (real == NULL) return NULL;
  profiled = *real;
  profiled.CreateSessionFromArray = create;
  return &profiled;
}

const OrtApiBase *ORT_API_CALL OrtGetApiBase(void) NO_EXCEPTION {
  void *library = dlopen(getenv("PROFILED_RUNTIME"), RTLD_NOW | RTLD_LOCAL);
  if (library == NULL) return NULL;
  const OrtApiBase *(*get)(void) = (const OrtApiBase *(*)(void))dlsym(library, "OrtGetApiBase");
  real_base = get();
  base = *real_base;
  base.GetApi = get_api;
  return &base;
}
