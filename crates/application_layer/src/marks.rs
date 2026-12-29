//! When each thing happens between a key or an event and its sound.
//!
//! A mark has a stage, a cause and a time. Nothing here waits nor reserves memory, because the marks are
//! always on.

mod causes;
mod continuation_stages;
mod cut_notice;
mod cut_stages;
mod echo_stages;
mod frame_state;
mod registration;
mod stages;
mod text_stages;
mod voice_stages;

pub use causes::{Causes, Key};
pub use continuation_stages::StageContinuation;
pub use cut_notice::NoticeCutoff;
pub use cut_stages::StageCutoff;
pub use echo_stages::StageEcho;
pub use frame_state::{Anticipated, Copied, MarkFrame, NoticeFrame};
pub use registration::RecordInRing;
pub use stages::{Marker, Stage};
pub use text_stages::StageText;
pub use voice_stages::StageSpeech;
