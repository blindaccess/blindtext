//! Bounded dimensions of an interleaved f32 plane, without access to external memory.
#![forbid(unsafe_code)]

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct DimensionOutput {
    pub pictures: usize,
    pub samples: usize,
    pub bytes: u32,
    pub stride: i32,
}

pub(super) fn dimension_output(
    capacity_bytes: u32,
    requested_item: u64,
    maximum_frames: usize,
    channels: u8,
) -> Option<DimensionOutput> {
    if !(1..=2).contains(&channels) {
        return None;
    }
    let channels = usize::from(channels);
    let stride = std::mem::size_of::<f32>().checked_mul(channels)?;
    let buffer_capacity = usize::try_from(capacity_bytes).ok()? / stride;
    let request = if requested_item == 0 {
        buffer_capacity
    } else {
        usize::try_from(requested_item).unwrap_or(usize::MAX)
    };
    let pictures = buffer_capacity.min(request).min(maximum_frames);
    let samples = pictures.checked_mul(channels)?;
    // A plane counted with 32 bits never passes what a slice can have.
    if pictures == 0 {
        return None;
    }
    Some(DimensionOutput {
        pictures,
        samples,
        bytes: u32::try_from(pictures.checked_mul(stride)?).ok()?,
        stride: i32::try_from(stride).ok()?,
    })
}

#[cfg(test)]
mod test_suite {
    use super::{DimensionOutput, dimension_output};

    #[test]
    fn mono_preserves_zero_request_bounds_and_incomplete_suffix() {
        assert_eq!(
            dimension_output(23, 0, 3, 1),
            Some(DimensionOutput {
                pictures: 3,
                samples: 3,
                bytes: 12,
                stride: 4
            })
        );
        assert_eq!(
            dimension_output(23, u64::MAX, 8192, 1),
            Some(DimensionOutput {
                pictures: 5,
                samples: 5,
                bytes: 20,
                stride: 4
            })
        );
        assert_eq!(
            dimension_output(23, 2, 8192, 1),
            Some(DimensionOutput {
                pictures: 2,
                samples: 2,
                bytes: 8,
                stride: 4
            })
        );
    }

    #[test]
    fn stereo_distinguishes_frames_samples_and_bytes() {
        assert_eq!(
            dimension_output(32, 0, 8192, 2),
            Some(DimensionOutput {
                pictures: 4,
                samples: 8,
                bytes: 32,
                stride: 8
            })
        );
        assert_eq!(
            dimension_output(32, 3, 8192, 2),
            Some(DimensionOutput {
                pictures: 3,
                samples: 6,
                bytes: 24,
                stride: 8
            })
        );
        assert_eq!(
            dimension_output(24, u64::MAX, 8192, 2),
            Some(DimensionOutput {
                pictures: 3,
                samples: 6,
                bytes: 24,
                stride: 8
            })
        );
        assert_eq!(
            dimension_output(15, 0, 8192, 2),
            Some(DimensionOutput {
                pictures: 1,
                samples: 2,
                bytes: 8,
                stride: 8
            })
        );
    }

    #[test]
    fn rejects_incomplete_frame_invalid_channels_and_empty_budget() {
        for (bytes, greatest, channels) in [
            (0, 8192, 1),
            (3, 8192, 1),
            (7, 8192, 2),
            (32, 0, 2),
            (32, 8192, 0),
            (32, 8192, 3),
        ] {
            assert_eq!(dimension_output(bytes, 0, greatest, channels), None);
        }
    }

    #[test]
    fn extreme_capacity_does_not_overflow_or_exceed_budget() {
        assert_eq!(
            dimension_output(u32::MAX, u64::MAX, 8192, 2),
            Some(DimensionOutput {
                pictures: 8192,
                samples: 16384,
                bytes: 65536,
                stride: 8
            })
        );
    }
}
