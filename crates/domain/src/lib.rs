//! own accessible model and pure rules, without input or output.

#![forbid(unsafe_code)]

mod accessible_event;
mod accessible_object;
mod braille_style;
mod cell_name;
mod change_text;
pub use cell_name::{hides_cell_content, is_cell_coordinate};
mod character_format;
mod clip_key;
mod current_status;
mod daniela_duration;
mod electron;
mod inference_device;
mod key_event;
mod live_region;
mod object_address;
mod page_summary;
mod paragraph_format;
mod relation;
mod relation_sources;
mod relations_structure;
mod review_rows;
mod role;
mod selected_parts;
mod speech_rate;
mod speed_daniela;
mod spelling;
mod stream_reader;
mod text_fixed;
mod text_position;
mod tone_daniela;

pub use accessible_event::{
    AccessibleEvent, ChildChange, DocumentChange, EventText, EventValue, Happening, ObjectProperty,
    WindowChange,
};
pub use accessible_object::{
    AccessibleObject, ApplicationActive, Attributes, Focus, ObjectId, WindowActive,
};
pub use braille_style::BrailleRoleStyle;
pub use change_text::ChangeText;
pub use character_format::{
    BaselinePosition, CharacterColor, CharacterColors, CharacterFormat, CharacterLanguage,
    CharacterLayout, CharacterTypography, CharacterValidity, DimensionsCharacter, FontEffect,
    FontStretch, FontStretchDegree, FontStyle, SmallCapsScope, StrikeThrough, TextAlignment,
    TextDecoration, TextDirection, TextWrapMode, UnderlineStyle, VariantCharacter,
};
pub use clip_key::KeyClipCharacter;
pub use current_status::{State, StateSet};
pub use electron::ElectronApplication;
pub use key_event::KeyEvent;
mod web_container;
mod web_metadata;
pub use daniela_duration::DanielaDuration;
pub use inference_device::InferenceDevice;
pub use live_region::{LiveChange, LivePoliteness, LiveRegion, LiveRelevance};
pub use object_address::{ObjectAddress, ReferenceObject};
pub use page_summary::PageSummary;
pub use paragraph_format::{
    DecorationLines, LineHeight, ParagraphFormat, VerticalAlign, WritingMode,
};
pub use relation::Relation;
pub use relation_sources::{SourcesSpoken, is_text_auxiliary, sources_spoken, sources_spoken_iter};
pub use relations_structure::{LevelTree, level_per_parents, position_per_members};
pub use review_rows::{
    ReviewBookmark, ReviewCoordinates, ReviewCursor, ReviewFragment, ReviewPoint, ReviewRows,
    ReviewSearch, ReviewUnit, RunMeasure,
};
pub use role::Role;
pub use selected_parts::SelectedParts;
pub use speech_rate::SpeechRate;
pub use speed_daniela::DanielaSpeed;
pub use spelling::{
    AlphabetPhonetic, ErrorAlphabetPhonetic, MAX_NAME_PHONETIC_BYTES, NamePhonetic, SpellingMode,
};
pub use stream_reader::{DirectionStream, TraversalStream};
pub use text_fixed::{TextFixed, say_if_cut, whole_words};
pub use text_position::{
    ChangeSelectionText, EditionConfirmed, ErrorPositionText, PositionCursor, RangeText, UnitText,
};
pub use tone_daniela::DanielaPitch;
pub use web_container::{Landmark, WebContainer};
pub use web_metadata::{AriaCurrent, AriaInvalid, AriaPopup, WebMetadata};

mod presentation;
pub use crate::presentation::{
    Courtesy, NumberStyle, OperatingMode, Priority, PunctuationLevel, SegmentPresentation,
    StyleUppercase, Verbosity,
};

mod reader_command;
mod rules_context;
mod user_profile;
pub use reader_command::{
    HeadingLevel, LiveRegionNavigation, NavigationDirection, ReaderCommand, StructuralElement,
};
pub use user_profile::{Language, LanguageTagError, Profile};
mod progress_percent;
pub use progress_percent::ProgressPercent;
mod priority_announcement;
mod private_role;
pub use priority_announcement::{ClassAnnouncement, priority_of};

mod reader_shortcuts;
pub use reader_shortcuts::{
    KEY_EXIT, KEY_SAY_ALL, KEY_WHERE_I_AM, MASK_READER, SHORTCUTS_READER, ShortcutReader,
};

pub use rules_context::{
    allows_simular_focus, ancestors_new, carries_amount_of_children, collapsible_review_container,
    default_activation_index, filter_state_selected, forgets_announcement, is_gnome_shell,
    is_role_window, is_view_general, level_tree_logical, must_announce_ancestor, repeats_focus,
};

mod keyboard_locks;
pub use keyboard_locks::{KeyboardLockState, KeyboardLocks, LockKey};
mod keyboard_coexistence;
pub use keyboard_coexistence::{Occurrence, Reaction, ResponseToTheKeyboard, StateKeyboard};

mod table_change;
mod table_navigation;
pub use table_change::FieldTable;
pub use table_navigation::{TableCellSpan, TablePosition, TableStep};
mod presentation_order;
mod rules_text;
mod state_transition;
pub use presentation_order::{
    CAPACITY_SEGMENTS, GroupPosition, MAXIMUM_ANCESTORS, PresentationData, SegmentsPresentation,
    sort_presentation,
};
pub use rules_text::{SegmentRepeated, repetition_character, segments_repeated};
pub use state_transition::{decide_change_state, object_current, remember_state};

mod civil_time;
pub use civil_time::CivilInstant;
mod system_report;
pub use system_report::{BatteryLevel, Charging, SystemUsage};
mod dates;
pub use dates::{Date, Hour};

mod segmentation;
pub use segmentation::{
    PartitionsIdentifier, Segmenter, clauses, partitions_identifier, sentences,
};

mod policy_cutoff_keyboard;
pub use policy_cutoff_keyboard::PolicyCutoffKeyboard;

mod policy_output_awake;
pub use policy_output_awake::{PolicyOutputAwake, SourceEnergy};

mod accessibility_settings;
pub use accessibility_settings::{
    ChangeSetting, KeySetting, PlanSettings, ReasonOmission, RequestSettings, SettingsSituation,
    decide_settings,
};

mod application_dictionaries;
pub use application_dictionaries::{
    ApplicationDictionaryKey, ApplicationDictionaryKeyError, CodeErrorLoadDictionaries,
    ErrorConfigurationDictionaries, MAX_DICTIONARIES_APPLICATION, MAX_KEY_DICTIONARY_BYTES,
    validate_keys_dictionaries,
};

mod preferences;
pub use preferences::{
    EchoMode, ErrorPreference, PAUSE_FINAL_PER_OMISSION_MS, PAUSE_MAXIMUM_PER_OMISSION_MS,
    PauseFinal, PauseMaximum, PauseMs, PreferenceKey, PreferenceValue, Preferences, ReaderKey,
    TextFormattingKey, VoicePath,
};

mod voice_name;
pub use voice_name::VoiceName;
mod text_granularity;
mod voice_settings;
mod web_place;
mod web_settings;
mod wire_values;
pub use text_granularity::TextGranularity;
pub use voice_settings::{ReaderVoice, VoiceKey, VoiceValue};
pub use web_place::WebPlace;
pub use web_settings::{WebKey, WebModeNotice, WebValue};
