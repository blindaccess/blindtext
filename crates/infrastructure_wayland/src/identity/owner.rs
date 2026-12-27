//! Says who may own the manager's name: a known compositor, or this process if it serves it.

use super::{CheckCompositor, ErrorIdentityCompositor, check_uid};

/// An owner that passed the checks.
pub(crate) enum TrustedOwner {
    /// The bus takes the identifier from the kernel, so no other process can claim it.
    ThisProcess,
    Compositor(CheckCompositor),
}

impl TrustedOwner {
    /// Checks the credentials that the bus reports for the owner.
    pub(crate) fn check(
        (pid, uid): (u32, u32),
        uid_expected: u32,
        own_service: bool,
    ) -> Result<Self, ErrorIdentityCompositor> {
        if own_service && pid == std::process::id() {
            check_uid(uid, uid_expected)?;
            return Ok(Self::ThisProcess);
        }
        CheckCompositor::open_resource(pid, uid, uid_expected).map(Self::Compositor)
    }

    /// Whether the owner needs every chord of the reader.
    pub(crate) const fn explicit_chords(&self) -> bool {
        match self {
            Self::ThisProcess => false,
            Self::Compositor(compositor) => compositor.explicit_chords(),
        }
    }

    /// Repeats the checks before the reader trusts the keys.
    pub(crate) fn revalidate(&self) -> Result<(), ErrorIdentityCompositor> {
        match self {
            Self::ThisProcess => Ok(()),
            Self::Compositor(compositor) => compositor.revalidate(),
        }
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn this_process_is_trusted_only_when_it_serves_and_for_the_same_user() {
        let own = std::process::id();
        assert!(TrustedOwner::check((own, 1000), 1000, true).is_ok());
        assert!(matches!(
            TrustedOwner::check((own, 1001), 1000, true),
            Err(ErrorIdentityCompositor::Uid { .. })
        ));
        assert!(TrustedOwner::check((own, 1000), 1000, false).is_err());
        // Another process is not trusted because this one serves the interface.
        assert!(TrustedOwner::check((1, 1000), 1000, true).is_err());
    }
}
