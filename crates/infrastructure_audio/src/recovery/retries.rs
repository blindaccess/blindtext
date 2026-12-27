use std::io::ErrorKind;

use ffi_pipewire::ErrorStream;

const EHOSTDOWN: i32 = 112;
const OPERATION_HOST_FALLEN: i32 = -EHOSTDOWN;

/// Identify missing or disconnected `PipeWire` servers.
#[must_use]
pub fn allows_retry(error: &ErrorStream) -> bool {
    match error {
        ErrorStream::Operation(-2 | -111 | OPERATION_HOST_FALLEN | -32) => true,
        ErrorStream::Creation(error) => {
            error.raw_os_error() == Some(EHOSTDOWN)
                || matches!(
                    error.kind(),
                    ErrorKind::NotFound | ErrorKind::ConnectionRefused | ErrorKind::BrokenPipe
                )
        }
        _ => false,
    }
}

/// Identify failures that another attempt with `PipeWire` cannot solve.
#[must_use]
pub fn needs_direct_output(error: &ErrorStream) -> bool {
    allows_retry(error)
        || matches!(
            error,
            ErrorStream::RuntimeIncompatible
                | ErrorStream::Symbol(_)
                | ErrorStream::ConfigurationLoops
        )
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn only_lasting_failures_leave_the_server() {
        for error in [
            ErrorStream::RuntimeIncompatible,
            ErrorStream::ConfigurationLoops,
            ErrorStream::Operation(OPERATION_HOST_FALLEN),
        ] {
            assert!(needs_direct_output(&error));
        }
        for error in [ErrorStream::NoAvailable, ErrorStream::Operation(-22)] {
            assert!(!needs_direct_output(&error));
        }
    }

    #[test]
    fn down_host_allows_retry_even_if_creation_fails() {
        let error = std::io::Error::from_raw_os_error(EHOSTDOWN);
        assert!(allows_retry(&ErrorStream::Creation(error)));
        assert!(allows_retry(&ErrorStream::Operation(OPERATION_HOST_FALLEN)));
    }
}
