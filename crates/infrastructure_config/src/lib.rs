//! The reader's preferences file (f31.001, decision 0062): TOML format at
//! `~/.config/blindtext/config.toml`, tolerant reading, and a write that keeps the rest.

#![forbid(unsafe_code)]

mod device_names;
mod file_path;
mod preference_names;
mod reading;
mod value_format;
mod voice_format;
mod web_format;
mod write_operation;

pub use device_names::{device_by_name, device_name};
pub use file_path::{FILE, FOLDER, data_directory, path_file, path_of_environment};
pub use preference_names::{key_by_name, key_name};
pub use reading::{
    NoticeConfiguration, Origin, PreferencesRead, StateFile, extract_text, read_file,
};
pub use value_format::{
    AcceptedValues, ValueInvalid, admitted_items, capitals_per_name, echo_per_name,
    key_reader_per_name, name_echo, name_key_reader, text_value, value_from_text,
};
pub use voice_format::{name_speech, speech_per_name};
pub use write_operation::{ErrorWriting, put_in_file, put_in_text, put_values_in_file};
