use super::{ErrorWarmupPiper, validate_pcm};

#[test]
fn accepts_finite_pcm_with_signal() {
    assert!(validate_pcm(&[0.0, -0.02, 0.013]).is_ok());
}

#[test]
fn rejects_nonfinite_samples_even_after_signal_is_found() {
    for invalidates in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(matches!(
            validate_pcm(&[0.5, invalidates]),
            Err(ErrorWarmupPiper::PcmNoFinite)
        ));
    }
}

#[test]
fn rejects_silent_pcm() {
    assert!(matches!(
        validate_pcm(&[0.0, -0.0]),
        Err(ErrorWarmupPiper::PcmSilent)
    ));
}

#[test]
fn rejects_empty_pcm() {
    assert!(matches!(validate_pcm(&[]), Err(ErrorWarmupPiper::PcmEmpty)));
}
