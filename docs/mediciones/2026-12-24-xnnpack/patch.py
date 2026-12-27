import os
p=os.path.expanduser("~/ortsrc/onnxruntime-1.31.1/onnxruntime/core/session/utils.cc")
s=open(p).read()
a="  ORT_API_RETURN_IF_STATUS_NOT_OK(sess.Initialize());\n\n  return nullptr;"
assert s.count(a)==1
s=s.replace(a,'''  if (const char* threads = std::getenv("CHECK_XNNPACK")) {
    ProviderOptions provider{{"intra_op_num_threads", threads}};
    auto factory = XnnpackProviderFactoryCreator::Create(provider, &sess.GetSessionOptions());
    ORT_API_RETURN_IF_STATUS_NOT_OK(sess.RegisterExecutionProvider(factory->CreateProvider()));
  }
'''+a)
s='#include <cstdlib>\n#include "core/providers/xnnpack/xnnpack_provider_factory_creator.h"\n'+s
open(p,"w").write(s)
