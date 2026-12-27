//! Validated reading of the Daniela v1 package.
//!
//! The three files must be published complete and stay stable during opening. Once finished, the
//! audio is its own immutable copy and does not depend on the files.
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ffi_onnxruntime::{ErrorMappingOrt, ModelOrtMapped, PolicyMemoryOrt};

const MAX_MANIFEST: u64 = 4096;
const MAX_INDEX: u64 = 4 * 1024 * 1024;
const MAX_AUDIO: u64 = 64 * 1024 * 1024;
const MAX_KEYS: usize = 50_000;
type ValueRange = (usize, usize);

/// Read or validation failure of a package.
#[derive(Debug, thiserror::Error)]
pub enum ErrorPackageDaniela {
    #[error("no se pudo abrir {file_item} del paquete")]
    Mapping {
        file_item: &'static str,
        #[source]
        cause: ErrorMappingOrt,
    },
    #[error("paquete inválido")]
    Invalid,
}

/// Owner of the validated data. The query does not allocate memory.
pub struct PackageDaniela {
    audio: ModelOrtMapped,
    key_codes: BTreeMap<String, ValueRange>,
}

impl PackageDaniela {
    /// Opens and fully validates a v1 package before exposing clips.
    ///
    /// # Errors
    /// Returns an error if the files cannot be read or do not meet the format.
    pub fn open_resource(dir: &Path) -> Result<Self, ErrorPackageDaniela> {
        let project_data = open_file(dir, "manifiesto.txt", MAX_MANIFEST)?;
        let (quantity, texts) = manifest(as_text(&project_data)?)?;
        let audio = open_file(dir, "audio.f32le", MAX_AUDIO)?;
        let key_codes = validate_index(dir, audio.bytes(), quantity, texts)?;
        Ok(Self { audio, key_codes })
    }

    /// Looks up an exact key; the clip cannot outlive the package.
    ///
    /// ```
    /// # use infrastructure_speech::package_daniela::PackageDaniela;
    /// fn valid(package: PackageDaniela) {
    ///     let clip = package.search_key("rol/001").unwrap();
    ///     let _ = clip.sequence_length();
    ///     drop(package);
    /// }
    /// ```
    /// ```compile_fail,E0505
    /// # use infrastructure_speech::package_daniela::PackageDaniela;
    /// fn invalid(package: PackageDaniela) {
    ///     let clip = package.search_key("rol/001").unwrap();
    ///     drop(package);
    ///     let _ = clip.sequence_length();
    /// }
    /// ```
    #[must_use]
    pub fn search_key(&self, keycode: &str) -> Option<ClipDaniela<'_>> {
        let &(startup_state, length) = self.key_codes.get(keycode)?;
        Some(ClipDaniela {
            bytes: &self.audio.bytes()[startup_state * 4..(startup_state + length) * 4],
        })
    }
}

/// Loan of a mono clip at 22,050 Hz.
pub struct ClipDaniela<'a> {
    bytes: &'a [u8],
}
impl ClipDaniela<'_> {
    /// Frequency of all clips in the v1 format, in Hz.
    pub const FREQUENCY_HZ: u32 = 22_050;

    /// Iterates the samples without allocating or depending on native alignment.
    pub fn samples(&self) -> impl ExactSizeIterator<Item = f32> + '_ {
        self.bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
    }

    /// Number of samples in the clip.
    #[must_use]
    pub fn sequence_length(&self) -> usize {
        self.bytes.len() / 4
    }
    /// Copies samples starting at `offset`; returns the number copied. An offset outside the clip
    /// or an empty destination copies no samples.
    pub fn copy_pcm(&self, offset: usize, destination: &mut [f32]) -> usize {
        let startup_state = offset.min(self.sequence_length()) * 4;
        let bytes = &self.bytes[startup_state..];
        let quantity = destination.len().min(bytes.len() / 4);
        for (output_result, demonstration) in destination
            .iter_mut()
            .zip(bytes.as_chunks::<4>().0.iter())
            .take(quantity)
        {
            *output_result = f32::from_le_bytes(*demonstration);
        }
        quantity
    }
}

fn validate_index(
    dir: &Path,
    bytes: &[u8],
    quantity: usize,
    texts: usize,
) -> Result<BTreeMap<String, ValueRange>, ErrorPackageDaniela> {
    if !bytes.len().is_multiple_of(4) {
        return Err(ErrorPackageDaniela::Invalid);
    }
    let data_index = open_file(dir, "indice.tsv", MAX_INDEX)?;
    let key_codes = item_index(as_text(&data_index)?, bytes.len() / 4)?;
    let ranges: BTreeSet<_> = key_codes.values().copied().collect();
    if key_codes.len() != quantity || ranges.len() != texts {
        return Err(ErrorPackageDaniela::Invalid);
    }
    validate_ranges(bytes, &ranges)?;
    Ok(key_codes)
}

fn open_file(
    dir: &Path,
    file_item: &'static str,
    upper_bound: u64,
) -> Result<ModelOrtMapped, ErrorPackageDaniela> {
    ModelOrtMapped::from_file_with_limit(&dir.join(file_item), PolicyMemoryOrt::Normal, upper_bound)
        .map_err(|cause| ErrorPackageDaniela::Mapping { file_item, cause })
}

fn as_text(project_data: &ModelOrtMapped) -> Result<&str, ErrorPackageDaniela> {
    std::str::from_utf8(project_data.bytes()).map_err(|_| ErrorPackageDaniela::Invalid)
}

fn manifest(spoken_text: &str) -> Result<(usize, usize), ErrorPackageDaniela> {
    let mut data_fields = BTreeMap::new();
    for text_line in spoken_text.lines() {
        let (keycode, input_value) = text_line
            .split_once('=')
            .ok_or(ErrorPackageDaniela::Invalid)?;
        if data_fields.insert(keycode, input_value).is_some() {
            return Err(ErrorPackageDaniela::Invalid);
        }
    }
    validate_fields(&data_fields)?;
    let key_codes = number_field(&data_fields, "claves")?;
    let texts = number_field(&data_fields, "textos_unicos")?;
    if !counts_valid(key_codes, texts) {
        return Err(ErrorPackageDaniela::Invalid);
    }
    Ok((key_codes, texts))
}

fn counts_valid(key_codes: usize, texts: usize) -> bool {
    key_codes > 0 && key_codes <= MAX_KEYS && texts > 0 && texts <= key_codes
}

fn number_field(
    data_fields: &BTreeMap<&str, &str>,
    object_name: &str,
) -> Result<usize, ErrorPackageDaniela> {
    data_fields
        .get(object_name)
        .ok_or(ErrorPackageDaniela::Invalid)?
        .parse()
        .map_err(|_| ErrorPackageDaniela::Invalid)
}

fn validate_fields(data_fields: &BTreeMap<&str, &str>) -> Result<(), ErrorPackageDaniela> {
    let expected_values = [
        ("version_formato", "1"),
        ("voz", "es_AR-daniela-high"),
        ("formato", "f32le"),
        ("canales", "1"),
        ("frecuencia_hz", "22050"),
    ];
    if data_fields.len() != 7
        || expected_values
            .iter()
            .any(|(keycode, input_value)| data_fields.get(keycode) != Some(input_value))
    {
        return Err(ErrorPackageDaniela::Invalid);
    }
    Ok(())
}

fn item_index(
    spoken_text: &str,
    total: usize,
) -> Result<BTreeMap<String, ValueRange>, ErrorPackageDaniela> {
    let mut line_count = spoken_text.lines();
    if line_count.next() != Some("clave\toffset_muestras\tlongitud_muestras") {
        return Err(ErrorPackageDaniela::Invalid);
    }
    let mut outcome = BTreeMap::new();
    for text_line in line_count {
        let (keycode, startup_state, length) = read_row(text_line, total)?;
        if outcome.len() >= MAX_KEYS
            || outcome
                .insert(keycode.to_owned(), (startup_state, length))
                .is_some()
        {
            return Err(ErrorPackageDaniela::Invalid);
        }
    }
    Ok(outcome)
}

fn read_row(text_line: &str, total: usize) -> Result<(&str, usize, usize), ErrorPackageDaniela> {
    let mut data_fields = text_line.split('\t');
    let keycode = data_fields.next().ok_or(ErrorPackageDaniela::Invalid)?;
    let startup_state: usize = data_fields
        .next()
        .ok_or(ErrorPackageDaniela::Invalid)?
        .parse()
        .map_err(|_| ErrorPackageDaniela::Invalid)?;
    let length: usize = data_fields
        .next()
        .ok_or(ErrorPackageDaniela::Invalid)?
        .parse()
        .map_err(|_| ErrorPackageDaniela::Invalid)?;
    validate_row(
        keycode,
        startup_state,
        length,
        total,
        data_fields.next().is_some(),
    )?;
    Ok((keycode, startup_state, length))
}

fn validate_row(
    keycode: &str,
    startup_state: usize,
    length: usize,
    total: usize,
    excess: bool,
) -> Result<(), ErrorPackageDaniela> {
    if keycode.is_empty()
        || keycode.len() > 128
        || excess
        || length == 0
        || startup_state
            .checked_add(length)
            .is_none_or(|end_point| end_point > total)
    {
        return Err(ErrorPackageDaniela::Invalid);
    }
    Ok(())
}

fn validate_ranges(bytes: &[u8], ranges: &BTreeSet<ValueRange>) -> Result<(), ErrorPackageDaniela> {
    let mut following = 0;
    for &(startup_state, length) in ranges {
        if startup_state != following {
            return Err(ErrorPackageDaniela::Invalid);
        }
        let end_point = startup_state
            .checked_add(length)
            .ok_or(ErrorPackageDaniela::Invalid)?;
        let mut event_signal = false;
        for b in bytes[startup_state * 4..end_point * 4].as_chunks::<4>().0 {
            let demonstration = f32::from_le_bytes(*b);
            if !demonstration.is_finite() {
                return Err(ErrorPackageDaniela::Invalid);
            }
            event_signal |= demonstration != 0.0;
        }
        if !event_signal {
            return Err(ErrorPackageDaniela::Invalid);
        }
        following = end_point;
    }
    if following != bytes.len() / 4 {
        return Err(ErrorPackageDaniela::Invalid);
    }
    Ok(())
}

#[cfg(test)]
mod test_suite;
