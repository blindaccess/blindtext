//! Configuration of an output stream: frequency, requested latency, maximum size and channels.

use super::output_result::ErrorStream;

#[derive(Debug, Clone, Copy)]
pub struct ConfigurationOutput {
    pub(super) frequency: u32,
    pub(super) latency_frames: u32,
    /// Frequency in which the requested latency is expressed (`node.latency` is `frames/base`);
    /// without it the stream's frequency is used.
    pub(super) base_latency: Option<u32>,
    pub(super) maximum_frames: usize,
    pub(super) channels: u8,
    pub(super) maintain_awake: bool,
}

impl ConfigurationOutput {
    /// Validates frequency, latency and maximum size before creating resources.
    /// # Errors
    /// Rejects null frequency or latency and a limit outside 1 to 8192.
    pub fn new_instance(
        frequency: u32,
        latency_frames: u32,
        maximum_frames: usize,
    ) -> Result<Self, ErrorStream> {
        Self::with_channels(frequency, latency_frames, maximum_frames, 1)
    }

    /// Configures interleaved stereo output, left followed by right.
    /// # Errors
    /// Rejects the same values as `nueva`.
    pub fn stereo(
        frequency: u32,
        latency_frames: u32,
        maximum_frames: usize,
    ) -> Result<Self, ErrorStream> {
        Self::with_channels(frequency, latency_frames, maximum_frames, 2)
    }

    /// Number of samples per frame of the configuration.
    #[must_use]
    pub const fn channels(&self) -> u8 {
        self.channels
    }

    /// Requests the latency (`node.latency`) as `latency_frames/base` instead of
    /// `latency_frames/frequency`. The pipewire graph counts its frames at its own frequency
    /// (almost always 48 kHz), and a stream at another frequency requests something different from
    /// what it seems if the base does not match. It is chosen before creating the stream.
    ///
    /// # Errors
    /// Rejects a null base or one greater than `i32::MAX`.
    pub fn with_latency_in(mut self, base: u32) -> Result<Self, ErrorStream> {
        if base == 0 || base > i32::MAX as u32 {
            return Err(ErrorStream::Configuration);
        }
        self.base_latency = Some(base);
        Ok(self)
    }

    /// The requested latency to pipewire, as `frames/base`.
    #[must_use]
    pub fn latency_requested(&self) -> (u32, u32) {
        (
            self.latency_frames,
            self.base_latency.unwrap_or(self.frequency),
        )
    }

    /// Keeps the node processing even without links if a driver is available. It is chosen before
    /// creating the stream; by default it keeps the idle pause.
    #[must_use]
    pub const fn with_maintain_awake(mut self, maintain_awake: bool) -> Self {
        self.maintain_awake = maintain_awake;
        self
    }

    /// Indicates whether this configuration requests processing without links.
    #[must_use]
    pub const fn maintains_awake(&self) -> bool {
        self.maintain_awake
    }

    fn with_channels(
        frequency: u32,
        latency_frames: u32,
        maximum_frames: usize,
        channels: u8,
    ) -> Result<Self, ErrorStream> {
        if (frequency == 0 || frequency > i32::MAX as u32)
            || latency_frames == 0
            || !(1..=8192).contains(&maximum_frames)
        {
            return Err(ErrorStream::Configuration);
        }
        Ok(Self {
            frequency,
            latency_frames,
            base_latency: None,
            maximum_frames,
            channels,
            maintain_awake: false,
        })
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn latency_defaults_to_stream_rate() {
        let config = ConfigurationOutput::new_instance(22_050, 128, 4096).unwrap();
        assert_eq!(config.latency_requested(), (128, 22_050));
    }

    #[test]
    fn latency_can_be_requested_at_another_rate() {
        let config = ConfigurationOutput::new_instance(22_050, 256, 4096)
            .unwrap()
            .with_latency_in(48_000)
            .unwrap();
        assert_eq!(config.latency_requested(), (256, 48_000));
    }

    #[test]
    fn rejects_invalid_base() {
        let config = ConfigurationOutput::new_instance(22_050, 256, 4096).unwrap();
        assert!(config.with_latency_in(0).is_err());
        assert!(config.with_latency_in(u32::MAX).is_err());
    }
}
