//! Mapping of D-Bus signatures to Rust types and to the reader and writer calls.

/// How an argument is exposed in the generated code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mapping {
    /// Number or boolean, with its type and the reader and writer methods.
    ScaleUp {
        rust: &'static str,
        read_from: &'static str,
        author: &'static str,
    },
    /// Text borrowed from the message.
    StringValue,
    /// Object path borrowed from the message.
    DirectoryPath,
    /// Signature borrowed from the message.
    MethodSignature,
    /// Compound type or variant: left to the reader or writer, without copying.
    Raw,
}

/// A type that is copied: its signature, how it is read and written, and its variant.
struct Scalar {
    signature: &'static str,
    rust: &'static str,
    read_from: &'static str,
    author: &'static str,
    variant: &'static str,
}

const fn scalar(
    signature: &'static str,
    rust: &'static str,
    [read_from, author]: [&'static str; 2],
    variant: &'static str,
) -> Scalar {
    Scalar {
        signature,
        rust,
        read_from,
        author,
        variant,
    }
}

const SCALARS: [Scalar; 9] = [
    scalar("y", "u8", ["read_byte", "write_byte"], "Byte"),
    scalar("b", "bool", ["read_boolean", "write_boolean"], "Boolean"),
    scalar("n", "i16", ["read_i16", "write_i16"], "I16"),
    scalar("q", "u16", ["read_u16", "write_u16"], "U16"),
    scalar("i", "i32", ["read_i32", "write_i32"], "I32"),
    scalar("u", "u32", ["read_u32", "write_u32"], "U32"),
    scalar("x", "i64", ["read_i64", "write_i64"], "I64"),
    scalar("t", "u64", ["read_u64", "write_u64"], "U64"),
    scalar("d", "f64", ["read_double", "write_double"], "Double"),
];

fn find_scalar(signature: &str) -> Option<&'static Scalar> {
    SCALARS.iter().find(|scalar| scalar.signature == signature)
}

/// Chooses the mapping of a single-type signature.
#[must_use]
pub fn map_values(signature: &str) -> Mapping {
    if let Some(scalar) = find_scalar(signature) {
        return Mapping::ScaleUp {
            rust: scalar.rust,
            read_from: scalar.read_from,
            author: scalar.author,
        };
    }
    match signature {
        "s" => Mapping::StringValue,
        "o" => Mapping::DirectoryPath,
        "g" => Mapping::MethodSignature,
        _ => Mapping::Raw,
    }
}

/// The `Amount` variant that the reader produces for a simple signature.
#[must_use]
pub fn variant_value(signature: &str) -> Option<&'static str> {
    if let Some(scalar) = find_scalar(signature) {
        return Some(scalar.variant);
    }
    match signature {
        "s" => Some("StringValue"),
        "o" => Some("DirectoryPath"),
        "g" => Some("MethodSignature"),
        _ => None,
    }
}

#[cfg(test)]
mod test_suite {
    use super::{Mapping, map_values, variant_value};
    use crate::model::{Access, Interface, Property};
    use crate::properties::generate_properties;

    // The types of D-Bus with the ones of Rust and of the reader, written apart from the generator.
    const EXPECTED: [(&str, &str, &str); 12] = [
        ("y", "u8", "Byte"),
        ("b", "bool", "Boolean"),
        ("n", "i16", "I16"),
        ("q", "u16", "U16"),
        ("i", "i32", "I32"),
        ("u", "u32", "U32"),
        ("x", "i64", "I64"),
        ("t", "u64", "U64"),
        ("d", "f64", "Double"),
        ("s", "&'a str", "StringValue"),
        ("o", "DirectoryPath<'a>", "DirectoryPath"),
        ("g", "MethodSignature<'a>", "MethodSignature"),
    ];

    // The function that reads a property gives the type of its signature, from the variant of that type.
    #[test]
    fn each_simple_property_is_read_as_its_type() {
        for (signature, rust, variant) in EXPECTED {
            assert_eq!(variant_value(signature), Some(variant));
            let property = Property {
                object_name: "Value".to_owned(),
                signature: signature.to_owned(),
                access_path: Access::Reading,
                details: None,
            };
            let interface = Interface {
                object_name: "org.example.Test".to_owned(),
                methods: Vec::new(),
                signals: Vec::new(),
                properties: vec![property],
            };
            let code = generate_properties(&[interface]);
            let (_, reading) = code.split_once("pub fn read_property_").unwrap();
            assert!(
                reading.contains(&format!("Result<Option<{rust}>, ErrorCable>")),
                "{code}"
            );
            assert!(reading.contains(&format!("!= b\"{signature}\"")), "{code}");
            let found: Vec<_> = reading.matches("Amount::").collect();
            assert_eq!(found.len(), 1, "{code}");
            assert!(
                reading.contains(&format!("Amount::{variant}(value) =>")),
                "{code}"
            );
            if let Mapping::ScaleUp { rust: written, .. } = map_values(signature) {
                assert_eq!(written, rust);
            }
        }
    }

    // Every simple type names a variant that the generated code will find.
    #[test]
    fn each_simple_type_has_an_existing_variant() {
        let reader = include_str!("../../infrastructure_dbus/src/amount.rs");
        for signature in "ybnqiuxtdsog".chars() {
            let variant = variant_value(&signature.to_string());
            let exists = |name: &str| reader.contains(&format!("    {name}("));
            assert!(variant.is_some_and(exists), "{signature}: {variant:?}");
        }
        assert_eq!(variant_value("as"), None);
    }
}
