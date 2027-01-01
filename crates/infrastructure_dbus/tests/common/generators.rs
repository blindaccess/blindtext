//! `proptest` generators: random signatures within the caps, and values that satisfy them.

use infrastructure_dbus::{Amount, DirectoryPath, ErrorCable, MethodSignature, TypeUnique, Writer};
use proptest::prelude::*;

/// Declares the simple types once: its code, its random values, how it is written and how it is
/// compared with what was read.
macro_rules! simple_types {
    ($($name:ident($owned:ty) = $code:literal, $values:expr,
        |$value:ident| $write:ident($argument:expr),
        [$written:ident $read:ident] $same:expr;)+) => {
        /// A type without anything inside.
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub enum Simple {
            $($name,)+
        }

        /// A value of a simple type.
        #[derive(Clone, Debug)]
        pub enum SimpleData {
            $($name($owned),)+
        }

        impl Simple {
            const ALL: &[Self] = &[$(Self::$name,)+];

            fn code(self) -> char {
                match self {
                    $(Self::$name => $code,)+
                }
            }

            fn values(self) -> BoxedStrategy<Data> {
                match self {
                    $(Self::$name => $values
                        .prop_map(|value| Data::Simple(SimpleData::$name(value)))
                        .boxed(),)+
                }
            }
        }

        impl SimpleData {
            fn write(&self, writer: &mut Writer<'_>) -> Result<(), ErrorCable> {
                match self {
                    $(Self::$name($value) => writer.$write($argument),)+
                }
            }

            fn same(&self, amount: &Amount<'_>) -> bool {
                match (self, amount) {
                    $((Self::$name($written), Amount::$name($read)) => $same,)+
                    _ => false,
                }
            }
        }
    };
}

simple_types! {
    Byte(u8) = 'y', any::<u8>(), |v| write_byte(*v), [a b] a == b;
    Boolean(bool) = 'b', any::<bool>(), |v| write_boolean(*v), [a b] a == b;
    I16(i16) = 'n', any::<i16>(), |v| write_i16(*v), [a b] a == b;
    U16(u16) = 'q', any::<u16>(), |v| write_u16(*v), [a b] a == b;
    I32(i32) = 'i', any::<i32>(), |v| write_i32(*v), [a b] a == b;
    U32(u32) = 'u', any::<u32>(), |v| write_u32(*v), [a b] a == b;
    I64(i64) = 'x', any::<i64>(), |v| write_i64(*v), [a b] a == b;
    U64(u64) = 't', any::<u64>(), |v| write_u64(*v), [a b] a == b;
    Double(f64) = 'd', any::<f64>(), |v| write_double(*v), [a b] a.to_bits() == b.to_bits();
    Descriptor(u32) = 'h', any::<u32>(), |v| write_descriptor(*v), [a b] a == b;
    StringValue(String) = 's', string(), |v| write_string(v),
        [a b] b.text() == Ok(a.as_str());
    DirectoryPath(String) = 'o', object_path(),
        |v| write_path(DirectoryPath::new(v.as_bytes())?), [a b] b.text() == a;
    MethodSignature(String) = 'g', signature_of_value(),
        |v| write_signature(MethodSignature::new(v.as_bytes())?),
        [a b] b.bytes() == a.as_bytes();
}

/// Test type, owner of its data so that `proptest` can store it.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Simple(Simple),
    Alternative,
    List(Box<Kind>),
    Dictionary(Box<Kind>, Box<Kind>),
    Structure(Vec<Kind>),
}

/// Test value, which also remembers the types that an empty container does not show.
#[derive(Clone, Debug)]
pub enum Data {
    Simple(SimpleData),
    Alternative(Kind, Box<Data>),
    List(Kind, Vec<Data>),
    Dictionary(Kind, Kind, Vec<(Data, Data)>),
    Structure(Vec<Data>),
}

impl Kind {
    /// Appends the signature of this type to `output_result`.
    pub fn signature(&self, output_result: &mut String) {
        match self {
            Self::Simple(simple) => output_result.push(simple.code()),
            Self::Alternative => output_result.push('v'),
            Self::List(element) => {
                output_result.push('a');
                element.signature(output_result);
            }
            Self::Dictionary(keycode, value) => {
                output_result.push_str("a{");
                keycode.signature(output_result);
                value.signature(output_result);
                output_result.push('}');
            }
            Self::Structure(data_fields) => {
                output_result.push('(');
                for field in data_fields {
                    field.signature(output_result);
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
    prop::sample::select(Simple::ALL).prop_map(Kind::Simple)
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

fn object_path() -> impl Strategy<Value = String> {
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

// The types that a variant may carry at this level, before knowing whether their signature fits.
fn variant_content(variants: u32) -> BoxedStrategy<Kind> {
    if variants == 0 {
        type_basic().boxed()
    } else {
        value_type().boxed()
    }
}

/// A variant with a value of one of these types, without the ones whose signature does not fit.
pub fn variant_of(types: BoxedStrategy<Kind>, variants: u32) -> BoxedStrategy<Data> {
    types
        .prop_filter("firma corta", fits_signature)
        .prop_flat_map(move |interior| {
            let value_copy = interior.clone();
            data_with_variants(interior, variants.saturating_sub(1)).prop_map(move |data_record| {
                Data::Alternative(value_copy.clone(), Box::new(data_record))
            })
        })
        .boxed()
}

fn data_with_variants(type_request: Kind, variants: u32) -> BoxedStrategy<Data> {
    match type_request {
        Kind::Simple(simple) => simple.values(),
        Kind::Alternative => variant_of(variant_content(variants), variants),
        Kind::List(element) => {
            let value_copy = (*element).clone();
            prop::collection::vec(data_with_variants(*element, variants), 0..4)
                .prop_map(move |elements| Data::List(value_copy.clone(), elements))
                .boxed()
        }
        Kind::Dictionary(keycode, value) => {
            let (copy_key, copy_value) = ((*keycode).clone(), (*value).clone());
            prop::collection::vec(
                (
                    data_with_variants(*keycode, variants),
                    data_with_variants(*value, variants),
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
            .map(|field| data_with_variants(field, variants))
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
                .map(|(keycode, value)| depth(keycode).max(depth(value)))
                .max()
                .unwrap_or(0)
        }
        Data::Simple(_) => 0,
    }
}

/// Writes a value with the crate's writer.
pub fn author(data_record: &Data, output_writer: &mut Writer<'_>) -> Result<(), ErrorCable> {
    match data_record {
        Data::Simple(value) => value.write(output_writer),
        Data::Alternative(type_interior, interior) => {
            let signature = type_interior.signature_text();
            output_writer.open_variant(TypeUnique::new(signature.as_bytes())?)?;
            author(interior, output_writer)?;
            output_writer.close_variant();
            Ok(())
        }
        Data::List(element, elements) => write_list(element, elements, output_writer),
        Data::Dictionary(keycode, value, entries) => {
            write_dictionary([keycode, value], entries, output_writer)
        }
        Data::Structure(data_fields) => write_structure(data_fields, output_writer),
    }
}

fn write_list(
    element: &Kind,
    elements: &[Data],
    output_writer: &mut Writer<'_>,
) -> Result<(), ErrorCable> {
    let signature = element.signature_text();
    let listing = output_writer.open_list(TypeUnique::new(signature.as_bytes())?)?;
    for data_record in elements {
        author(data_record, output_writer)?;
    }
    output_writer.close_list(listing)
}

fn write_dictionary(
    [keycode, value]: [&Kind; 2],
    entries: &[(Data, Data)],
    output_writer: &mut Writer<'_>,
) -> Result<(), ErrorCable> {
    let signature = format!(
        "a{{{}{}}}",
        keycode.signature_text(),
        value.signature_text()
    );
    let complete_item = TypeUnique::new(signature.as_bytes())?;
    let input_entry = complete_item
        .element()
        .ok_or(ErrorCable::SignatureIncomplete)?;
    let listing = output_writer.open_list(input_entry)?;
    for (keycode, value) in entries {
        write_structure([keycode, value], output_writer)?;
    }
    output_writer.close_list(listing)
}

/// Writes a structure or a dictionary entry, which go the same way.
fn write_structure<'a>(
    data_fields: impl IntoIterator<Item = &'a Data>,
    output_writer: &mut Writer<'_>,
) -> Result<(), ErrorCable> {
    output_writer.open_structure()?;
    for field in data_fields {
        author(field, output_writer)?;
    }
    output_writer.close_structure();
    Ok(())
}

/// `true` if what was read matches what was written. It walks everything, validating everything.
pub fn coincides(data_record: &Data, amount: Amount<'_>) -> bool {
    match (data_record, amount) {
        (Data::Simple(written), read) => written.same(&read),
        (Data::Alternative(type_interior, interior), Amount::Alternative(variant)) => {
            variant.value_type().bytes() == type_interior.signature_text().as_bytes()
                && variant
                    .value()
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
        input_values
            .next()
            .is_some_and(|amount| amount.is_ok_and(|amount| coincides(data_record, amount)))
    }) && input_values.next().is_none()
}
