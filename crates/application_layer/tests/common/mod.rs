//! safe test doubles with fixed storage, shared by regression tests and measurement.

#![allow(dead_code, clippy::unwrap_used)]

use application_layer::*;
use domain::{
    AccessibleObject, Attributes, Language, NumberStyle, ObjectId, OperatingMode, Priority,
    Profile, PunctuationLevel, RangeText, Role, StateSet, StyleUppercase, Verbosity,
};
use std::cell::Cell;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    SourceState,
    Speech,
    Audio,
    Capacity,
}

pub fn id(input_value: u32) -> ObjectId {
    ObjectId::new_item(input_value).unwrap()
}

pub fn accessible_object(id: ObjectId, object_name: &str, role: Role) -> AccessibleObject<'_> {
    AccessibleObject {
        id,
        role,
        states: StateSet::default(),
        object_name: Some(object_name),
        details: None,
        parent_node: None,
        amount_children: None,
        size_of_group: None,
        index_in_parent: None,
        attributes: Attributes::default(),
    }
}

pub fn user_profile(language: &str) -> Profile<'_> {
    Profile {
        object_name: "pruebas",
        language: Language::new_item(language).unwrap(),
        verbosity: Verbosity::Brief,
        level_score: PunctuationLevel::NothingSelected,
        style_uppercase: StyleUppercase::Nothing,
        style_numbers: NumberStyle::Words,
    }
}

pub fn change_event(destination: Option<ObjectId>) -> ChangePresentation<'static> {
    ChangePresentation {
        destination,
        user_profile: user_profile("es-AR"),
        ancestors_new: &[],
        selection_continues_focus: false,
    }
}

pub struct DoubleSource<'a> {
    pub objects: &'a [AccessibleObject<'a>],
    pub fail_operation: bool,
}
impl AccessibleSource for DoubleSource<'_> {
    type Error = Failure;
    fn next_event(&mut self) -> Result<Option<EventAccessible>, Failure> {
        Ok(None)
    }
    fn accessible_object(&self, id: ObjectId) -> Result<Option<AccessibleObject<'_>>, Failure> {
        if self.fail_operation {
            return Err(Failure::SourceState);
        }
        Ok(self
            .objects
            .iter()
            .copied()
            .find(|accessible_object| accessible_object.id == id))
    }
    fn spoken_text(&self, id: ObjectId, range_extent: RangeText) -> Result<Option<&str>, Failure> {
        let Some(spoken_text) = self
            .accessible_object(id)?
            .and_then(|accessible_object| accessible_object.object_name)
        else {
            return Ok(None);
        };
        let startup_state = spoken_text
            .char_indices()
            .map(|(item_index, _)| item_index)
            .chain(Some(spoken_text.len()))
            .nth(range_extent.startup_state());
        let end_point = spoken_text
            .char_indices()
            .map(|(item_index, _)| item_index)
            .chain(Some(spoken_text.len()))
            .nth(range_extent.end_point());
        Ok(startup_state
            .zip(end_point)
            .and_then(|(startup_state, end_point)| spoken_text.get(startup_state..end_point)))
    }
    fn grid_cell(
        &self,
        _table: ObjectId,
        _row: u32,
        _column: u32,
    ) -> Result<Option<ObjectId>, Failure> {
        Ok(None)
    }
    fn actions(&self, _id: ObjectId) -> Result<&[ActionAccessible<'_>], Failure> {
        Ok(&[])
    }
    fn execute_action(&mut self, _id: ObjectId, _index: u32) -> Result<(), Failure> {
        // the double does not announce actions: an unannounced request must be rejected.
        Err(Failure::SourceState)
    }
}

pub struct DoubleSpeech<'a> {
    pub spoken_text: [u8; 1024],
    pub used: usize,
    pub beginnings: u32,
    pub cancellations: u32,
    pub fail_start: bool,
    pub fail_cancellation: bool,
    pub order: Option<&'a Cell<u32>>,
    pub step_start: u32,
    pub step_cancellation: u32,
    pub precedence: Option<Priority>,
}
impl Default for DoubleSpeech<'_> {
    fn default() -> Self {
        Self {
            spoken_text: [0; 1024],
            used: 0,
            beginnings: 0,
            cancellations: 0,
            fail_start: false,
            fail_cancellation: false,
            order: None,
            step_start: 0,
            step_cancellation: 0,
            precedence: None,
        }
    }
}
impl DoubleSpeech<'_> {
    pub fn announcement(&self) -> &str {
        std::str::from_utf8(&self.spoken_text[..self.used]).unwrap()
    }
}
fn stamp(order: Option<&Cell<u32>>) -> u32 {
    order.map_or(0, |order| {
        order.set(order.get() + 1);
        order.get()
    })
}
impl SpeechEngine for DoubleSpeech<'_> {
    type Error = Failure;
    fn launch(&mut self, spoken_text: &str, precedence: Priority) -> Result<(), Failure> {
        self.beginnings += 1;
        self.step_start = stamp(self.order);
        if self.fail_start {
            return Err(Failure::Speech);
        }
        let destination = self
            .spoken_text
            .get_mut(..spoken_text.len())
            .ok_or(Failure::Capacity)?;
        destination.copy_from_slice(spoken_text.as_bytes());
        self.used = spoken_text.len();
        self.precedence = Some(precedence);
        Ok(())
    }
    fn synthesize(&mut self, destination: &mut [f32]) -> Result<ChunkSpeech, Failure> {
        let quantity = destination.len().min(2);
        destination[..quantity].fill(0.5);
        Ok(ChunkSpeech {
            samples: quantity,
            completed_record: true,
        })
    }
    fn cancel(&mut self) -> Result<(), Failure> {
        self.cancellations += 1;
        self.step_cancellation = stamp(self.order);
        if self.fail_cancellation {
            Err(Failure::Speech)
        } else {
            Ok(())
        }
    }
}

#[derive(Default)]
pub struct DoubleAudio<'a> {
    pub cuts: u32,
    pub fail_cutoff: bool,
    pub order: Option<&'a Cell<u32>>,
    pub step_cutoff: u32,
}
impl AudioOutput for DoubleAudio<'_> {
    type Error = Failure;
    fn author(&mut self, samples: &[f32]) -> Result<usize, Failure> {
        Ok(samples.len())
    }
    fn cut_off(&mut self) -> Result<(), Failure> {
        self.cuts += 1;
        self.step_cutoff = stamp(self.order);
        if self.fail_cutoff {
            Err(Failure::Audio)
        } else {
            Ok(())
        }
    }
}

#[derive(Default)]
pub struct DoubleInput {
    pub grabs: usize,
    pub operation_mode: Option<OperatingMode>,
}
impl InputKeyboard for DoubleInput {
    type Error = Failure;
    fn next_key(&mut self) -> Result<Option<Key<'_>>, Failure> {
        Ok(None)
    }
    fn capture_record(&mut self, keycaps: &[Key<'_>]) -> Result<(), Failure> {
        self.grabs = keycaps.len();
        Ok(())
    }
    fn set_mode(&mut self, operation_mode: OperatingMode) -> Result<(), Failure> {
        self.operation_mode = Some(operation_mode);
        Ok(())
    }
}

pub struct DoublePointer(pub Option<ObjectId>);
impl LocatorPointer for DoublePointer {
    type Error = Failure;
    fn object_under_pointer(&self) -> Result<Option<ObjectId>, Failure> {
        Ok(self.0)
    }
}

#[derive(Default)]
pub struct DoubleBraille {
    pub quantity: usize,
}
impl OutputBraille for DoubleBraille {
    type Error = Failure;
    fn author(&mut self, cells: &[u8]) -> Result<(), Failure> {
        self.quantity = cells.len();
        Ok(())
    }
    fn next_key(&mut self) -> Result<Option<KeyBraille>, Failure> {
        Ok(None)
    }
}

pub struct DoubleSelector;
impl SelectorDevice for DoubleSelector {
    type Error = Failure;
    fn select_item(&mut self) -> Result<DeviceInference, Failure> {
        Ok(DeviceInference(1))
    }
}

pub struct DoubleMathematics;
impl ConverterMathematics for DoubleMathematics {
    type Error = Failure;
    fn transform(
        &mut self,
        _expression: &str,
        voice: &mut [u8],
        braille: &mut [u8],
    ) -> Result<ConversionMathematics, Failure> {
        if voice.len() < 3 || braille.is_empty() {
            return Err(Failure::Capacity);
        }
        voice[..3].copy_from_slice(b"uno");
        braille[0] = 1;
        Ok(ConversionMathematics {
            bytes_speech: 3,
            cells_braille: 1,
        })
    }
}

pub struct DoublePreferences<'a> {
    pub user_profile: Profile<'a>,
    pub guardados: usize,
}
impl StoragePreferences for DoublePreferences<'_> {
    type Error = Failure;
    fn read_from(&self, object_name: &str) -> Result<Option<Profile<'_>>, Failure> {
        Ok((object_name == self.user_profile.object_name).then_some(self.user_profile))
    }
    fn store_value(&mut self, user_profile: Profile<'_>) -> Result<(), Failure> {
        if user_profile != self.user_profile {
            return Err(Failure::Capacity);
        }
        self.guardados += 1;
        Ok(())
    }
}

pub struct DoubleClock(pub Duration);
impl ClockMonotonic for DoubleClock {
    fn currently(&self) -> Duration {
        self.0
    }
}

#[derive(Default)]
pub struct DoubleRecord {
    pub last_item: Option<(u8, u32, u64)>,
    pub count_value: u64,
}
impl RecordLatency for DoubleRecord {
    fn stamp(&mut self, stage: u8, cause: u32, nanos: u64) {
        self.last_item = Some((stage, cause, nanos));
        self.count_value += 1;
    }
    fn losses(&self) -> u64 {
        0
    }
}
