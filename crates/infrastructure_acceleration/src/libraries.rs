//! Inference runtimes the dynamic loader can find, probed with `dlopen` and never linked.

use std::ffi::CStr;

/// A runtime library the selection bench may use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runtime {
    OnnxRuntime,
    OpenVino,
    LevelZero,
    OpenCl,
    Cuda,
    Hip,
}

/// Each runtime with the library names the loader is asked for, in order.
pub const RUNTIME_LIBRARIES: [(Runtime, &[&CStr]); 6] = [
    (
        Runtime::OnnxRuntime,
        &[c"libonnxruntime.so.1", c"libonnxruntime.so"],
    ),
    (Runtime::OpenVino, &[c"libopenvino_c.so", c"libopenvino.so"]),
    (Runtime::LevelZero, &[c"libze_loader.so.1"]),
    (Runtime::OpenCl, &[c"libOpenCL.so.1"]),
    (Runtime::Cuda, &[c"libcuda.so.1"]),
    (Runtime::Hip, &[c"libamdhip64.so"]),
];

/// Returns the runtimes whose library `available` finds, in table order.
#[must_use]
pub fn detect_libraries(available: impl Fn(&CStr) -> bool) -> Vec<Runtime> {
    RUNTIME_LIBRARIES
        .iter()
        .filter(|(_, names)| names.iter().any(|name| available(name)))
        .map(|(runtime, _)| *runtime)
        .collect()
}

#[cfg(test)]
mod test_suite {
    use super::{Runtime, detect_libraries};

    #[test]
    fn any_name_of_a_runtime_is_enough() {
        let found = detect_libraries(|name| {
            matches!(name.to_bytes(), b"libonnxruntime.so" | b"libOpenCL.so.1")
        });
        assert_eq!(found, vec![Runtime::OnnxRuntime, Runtime::OpenCl]);
    }
}
