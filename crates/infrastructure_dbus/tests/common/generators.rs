//! `proptest` generators: random signatures within the caps, and values that satisfy them.

use infrastructure_dbus::{Amount, DirectoryPath, ErrorCable, MethodSignature, TypeUnique, Writer};
use proptest::prelude::*;

/// Test type, owner of its data so that `proptest` can store it.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Byte,
    Boolean,
    I16,
    U16,
    I32,
    U32,
    I64,
    U64,
    Double,
    Descriptor,
    StringValue,
    DirectoryPath,
    MethodSignature,
    Alternative,
    List(Box<Kind>),
    Dictionary(Box<Kind>, Box<Kind>),
    Structure(Vec<Kind>),
}

/// Test value, which also remembers the types that an empty container does not show.
#[derive(Clone, Debug)]
pub enum Data {
    Byte(u8),
    Boolean(bool),
    I16(i16),
    U16(u16),
    I32(i32),
    U32(u32),
    I64(i64),
    U64(u64),
    Double(f64),
    Descriptor(u32),
    StringValue(String),
    DirectoryPath(String),
    MethodSignature(String),
    Alternative(Kind, Box<Data>),
    List(Kind, Vec<Data>),
    Dictionary(Kind, Kind, Vec<(Data, Data)>),
    Structure(Vec<Data>),
}

impl Kind {
    /// Appends the signature of this type to `output_result`.
    pub fn signature(&self, output_result: &mut String) {
        match self {
            Self::Byte => output_result.push('y'),
            Self::Boolean => output_result.push('b'),
            Self::I16 => output_result.push('n'),
            Self::U16 => output_result.push('q'),
            Self::I32 => output_result.push('i'),
            Self::U32 => output_result.push('u'),
            Self::I64 => output_result.push('x'),
            Self::U64 => output_result.push('t'),
            Self::Double => output_result.push('d'),
            Self::Descriptor => output_result.push('h'),
            Self::StringValue => output_result.push('s'),
            Self::DirectoryPath => output_result.push('o'),
            Self::MethodSignature => output_result.push('g'),
            Self::Alternative => output_result.push('v'),
            Self::List(element) => {
                output_result.push('a');
                element.signature(output_result);
            }
            Self::Dictionary(keycode, input_value) => {
                output_result.push_str("a{");
                keycode.signature(output_result);
                input_value.signature(output_result);
                output_result.push('}');
            }
            Self::Structure(data_fields) => {
                output_result.push('(');
                for data_field in data_fields {
                    data_field.signature(output_result);
                }
                output_result.push(')');
            }
        }
    }

    pub fn signature_text(&self) -> String {
        let mut output_result = String::new();
        self.signature(&mut output_result);
        output_result
    }
}

/// Signature of a list of types.
pub fn signature_of(types: &[Kind]) -> String {
    let mut output_result = String::new();
    for value_type in types {
        value_type.signature(&mut output_result);
    }
    output_result
}

fn type_basic() -> impl Strategy<Value = Kind> {
    prop_oneof![
        Just(Kind::Byte),
        Just(Kind::Boolean),
        Just(Kind::I16),
        Just(Kind::U16),
        Just(Kind::I32),
        Just(Kind::U32),
        Just(Kind::I64),
        Just(Kind::U64),
        Just(Kind::Double),
        Just(Kind::Descriptor),
        Just(Kind::StringValue),
        Just(Kind::DirectoryPath),
        Just(Kind::MethodSignature),
    ]
}

/// Any type with up to 5 levels of containers.
pub fn value_type() -> impl Strategy<Value = Kind> {
    prop_oneof![type_basic(), Just(Kind::Alternative)].prop_recursive(5, 32, 4, |interior| {
        prop_oneof![
            interior.clone().prop_map(|e| Kind::List(Box::new(e))),
            (type_basic(), interior.clone())
                .prop_map(|(c, v)| Kind::Dictionary(Box::new(c), Box::new(v))),
            prop::collection::vec(interior, 1..5).prop_map(Kind::Structure),
        ]
    })
}

/// A type wrapped in many lists and structures, up to the specification's caps.
pub fn type_deep() -> impl Strategy<Value = Kind> {
    (0_usize..=32, 0_usize..=32, type_basic()).prop_map(|(lists, structures, base)| {
        let mut value_type = base;
        for _ in 0..structures {
            value_type = Kind::Structure(vec![value_type]);
        }
        for _ in 0..lists {
            value_type = Kind::List(Box::new(value_type));
        }
        value_type
    })
}

fn string() -> impl Strategy<Value = String> {
    "[^\u{0}]{0,12}"
}

fn file_path() -> impl Strategy<Value = String> {
    prop_oneof![Just("/".to_owned()), "(/[A-Za-z0-9_]{1,6}){1,4}"]
}

fn signature_of_value() -> impl Strategy<Value = String> {
    value_type()
        .prop_filter("firma corta", fits_signature)
        .prop_map(|value_type| value_type.signature_text())
}

/// A variant writes its content with its own signature, which has the same limit of 255 bytes.
pub fn fits_signature(value_type: &Kind) -> bool {
    value_type.signature_text().len() <= 255
}

/// A value for a type. Variants choose their content up to 3 levels deeper.
pub fn data_record(type_request: Kind) -> BoxedStrategy<Data> {
    data_with_variants(type_request, 3)
}

// The types that a variant may carry at this level.
fn variant_content(variants: u32) -> BoxedStrategy<Kind> {
    let interior = if variants == 0 {
        type_basic().boxed()
    } else {
        value_type().boxed()
    };
    interior.prop_filter("firma corta", fits_signature).boxed()
}

fn data_with_variants(type_request: Kind, variants: u32) -> BoxedStrategy<Data> {
    match type_request {
        Kind::Byte => any::<u8>().prop_map(Data::Byte).boxed(),
        Kind::Boolean => any::<bool>().prop_map(Data::Boolean).boxed(),
        Kind::I16 => any::<i16>().prop_map(Data::I16).boxed(),
        Kind::U16 => any::<u16>().prop_map(Data::U16).boxed(),
        Kind::I32 => any::<i32>().prop_map(Data::I32).boxed(),
        Kind::U32 => any::<u32>().prop_map(Data::U32).boxed(),
        Kind::I64 => any::<i64>().prop_map(Data::I64).boxed(),
        Kind::U64 => any::<u64>().prop_map(Data::U64).boxed(),
        Kind::Double => any::<f64>().prop_map(Data::Double).boxed(),
        Kind::Descriptor => any::<u32>().prop_map(Data::Descriptor).boxed(),
        Kind::StringValue => string().prop_map(Data::StringValue).boxed(),
        Kind::DirectoryPath => file_path().prop_map(Data::DirectoryPath).boxed(),
        Kind::MethodSignature => signature_of_value().prop_map(Data::MethodSignature).boxed(),
        Kind::Alternative => variant_content(variants)
            .prop_flat_map(move |interior| {
                let value_copy = interior.clone();
                data_with_variants(interior, variants.saturating_sub(1)).prop_map(
                    move |data_record| Data::Alternative(value_copy.clone(), Box::new(data_record)),
                )
            })
            .boxed(),
        Kind::List(element) => {
            let value_copy = (*element).clone();
            prop::collection::vec(data_with_variants(*element, variants), 0..4)
                .prop_map(move |elements| Data::List(value_copy.clone(), elements))
                .boxed()
        }
        Kind::Dictionary(keycode, input_value) => {
            let (copy_key, copy_value) = ((*keycode).clone(), (*input_value).clone());
            prop::collection::vec(
                (
                    data_with_variants(*keycode, variants),
                    data_with_variants(*input_value, variants),
                ),
                0..4,
            )
            .prop_map(move |entries| {
                Data::Dictionary(copy_key.clone(), copy_value.clone(), entries)
            })
            .boxed()
        }
        Kind::Structure(data_fields) => data_fields
            .into_iter()
            .map(|data_field| data_with_variants(data_field, variants))
            .collect::<Vec<_>>()
            .prop_map(Data::Structure)
            .boxed(),
    }
}

/// A value for a deep type: each list carries one element, to reach the bottom.
pub fn data_deep(type_request: &Kind) -> BoxedStrategy<Data> {
    match type_request {
        Kind::List(element) => {
            let value_copy = (**element).clone();
            data_deep(element)
                .prop_map(move |data_record| Data::List(value_copy.clone(), vec![data_record]))
                .boxed()
        }
        Kind::Structure(data_fields) => data_fields
            .iter()
            .map(data_deep)
            .collect::<Vec<_>>()
            .prop_map(Data::Structure)
            .boxed(),
        other_item => data_record(other_item.clone()),
    }
}

/// Container depth of a value, counting variants.
pub fn depth(data_record: &Data) -> usize {
    match data_record {
        Data::Alternative(_, interior) => 1 + depth(interior),
        Data::List(_, elements) | Data::Structure(elements) => {
            1 + elements.iter().map(depth).max().unwrap_or(0)
        }
        Data::Dictionary(_, _, entries) => {
            2 + entries
                .iter()
                .map(|(keycode, input_value)| depth(keycode).max(depth(input_value)))
                .max()
                .unwrap_or(0)
        }
        _ => 0,
    }
}

/// Writes a value with the crate's writer.
pub fn author(data_record: &Data, output_writer: &mut Writer<'_>) -> Result<(), ErrorCable> {
    match data_record {
        Data::Byte(input_value) => output_writer.write_byte(*input_value),
        Data::Boolean(input_value) => output_writer.write_boolean(*input_value),
        Data::I16(input_value) => output_writer.write_i16(*input_value),
        Data::U16(input_value) => output_writer.write_u16(*input_value),
        Data::I32(input_value) => output_writer.write_i32(*input_value),
        Data::U32(input_value) => output_writer.write_u32(*input_value),
        Data::I64(input_value) => output_writer.write_i64(*input_value),
        Data::U64(input_value) => output_writer.write_u64(*input_value),
        Data::Double(input_value) => output_writer.write_double(*input_value),
        Data::Descriptor(input_value) => output_writer.write_descriptor(*input_value),
        Data::StringValue(input_value) => output_writer.write_string(input_value),
        Data::DirectoryPath(input_value) => {
            output_writer.write_path(DirectoryPath::new(input_value.as_bytes())?)
        }
        Data::MethodSignature(input_value) => {
            output_writer.write_signature(MethodSignature::new(input_value.as_bytes())?)
        }
        Data::Alternative(type_interior, interior) => {
            let signature = type_interior.signature_text();
            output_writer.open_variant(TypeUnique::new(signature.as_bytes())?)?;
            author(interior, output_writer)?;
            output_writer.close_variant();
            Ok(())
        }
        Data::List(element, elements) => {
            let signature = element.signature_text();
            let listing = output_writer.open_list(TypeUnique::new(signature.as_bytes())?)?;
            for data_record in elements {
                author(data_record, output_writer)?;
            }
            output_writer.close_list(listing)
        }
        Data::Dictionary(keycode, input_value, entries) => {
            let signature = format!(
                "a{{{}{}}}",
                keycode.signature_text(),
                input_value.signature_text()
            );
            let complete_item = TypeUnique::new(signature.as_bytes())?;
            let input_entry = complete_item
                .element()
                .ok_or(ErrorCable::SignatureIncomplete)?;
            let listing = output_writer.open_list(input_entry)?;
            for (keycode, input_value) in entries {
                output_writer.open_structure()?;
                author(keycode, output_writer)?;
                author(input_value, output_writer)?;
                output_writer.close_structure();
            }
            output_writer.close_list(listing)
        }
        Data::Structure(data_fields) => {
            output_writer.open_structure()?;
            for data_field in data_fields {
                author(data_field, output_writer)?;
            }
            output_writer.close_structure();
            Ok(())
        }
    }
}

/// `true` if what was read matches what was written. It walks everything, validating everything.
pub fn coincides(data_record: &Data, input_value: Amount<'_>) -> bool {
    match (data_record, input_value) {
        (Data::Byte(a), Amount::Byte(b)) => *a == b,
        (Data::Boolean(a), Amount::Boolean(b)) => *a == b,
        (Data::I16(a), Amount::I16(b)) => *a == b,
        (Data::U16(a), Amount::U16(b)) => *a == b,
        (Data::I32(a), Amount::I32(b)) => *a == b,
        (Data::U32(a), Amount::U32(b)) | (Data::Descriptor(a), Amount::Descriptor(b)) => *a == b,
        (Data::I64(a), Amount::I64(b)) => *a == b,
        (Data::U64(a), Amount::U64(b)) => *a == b,
        (Data::Double(a), Amount::Double(b)) => a.to_bits() == b.to_bits(),
        (Data::StringValue(a), Amount::StringValue(b)) => b.spoken_text() == Ok(a.as_str()),
        (Data::DirectoryPath(a), Amount::DirectoryPath(b)) => b.spoken_text() == a,
        (Data::MethodSignature(a), Amount::MethodSignature(b)) => b.bytes() == a.as_bytes(),
        (Data::Alternative(type_interior, interior), Amount::Alternative(variant)) => {
            variant.value_type().bytes() == type_interior.signature_text().as_bytes()
                && variant
                    .input_value()
                    .is_ok_and(|contents_value| coincides(interior, contents_value))
        }
        (Data::List(_, elements), Amount::List(listing)) => are_equal(elements, listing),
        (Data::Dictionary(_, _, entries), Amount::Dictionary(mut dictionary)) => {
            entries.iter().all(|(keycode, contents_value)| {
                dictionary.next().is_some_and(|input_entry| {
                    input_entry
                        .is_ok_and(|(c, v)| coincides(keycode, c) && coincides(contents_value, v))
                })
            }) && dictionary.next().is_none()
        }
        (Data::Structure(data_fields), Amount::Structure(input_values)) => {
            are_equal(data_fields, input_values)
        }
        _ => false,
    }
}

fn are_equal<'a>(
    project_data: &[Data],
    mut input_values: impl Iterator<Item = Result<Amount<'a>, ErrorCable>>,
) -> bool {
    project_data.iter().all(|data_record| {
        input_values.next().is_some_and(|input_value| {
            input_value.is_ok_and(|input_value| coincides(data_record, input_value))
        })
    }) && input_values.next().is_none()
}
