//! The device that computes the neural voice.

/// Where Daniela runs. Any failure of an accelerator returns to [`Self::Processor`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum InferenceDevice {
    /// The CPU provider of ONNX Runtime.
    #[default]
    Processor,
    /// `OpenVINO` on the CPU.
    OpenVinoProcessor,
    /// `OpenVINO` on an Intel graphics card.
    OpenVinoGraphics,
    /// `OpenVINO` on an Intel neural processor.
    OpenVinoNeural,
}

impl InferenceDevice {
    /// Every device, in the order shown to the user.
    pub const ALL: [Self; 4] = [
        Self::Processor,
        Self::OpenVinoProcessor,
        Self::OpenVinoGraphics,
        Self::OpenVinoNeural,
    ];
}
