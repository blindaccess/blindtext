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
    use super::variant_value;

    // Every simple type names a variant that the generated code will find.
    #[test]
    fn each_simple_type_has_an_existing_variant() {
        let reader = include_str!("../../infrastructure_dbus/src/input_value.rs");
        for signature in "ybnqiuxtdsog".chars() {
            let variant = variant_value(&signature.to_string());
            let exists = |name: &str| reader.contains(&format!("    {name}("));
            assert!(variant.is_some_and(exists), "{signature}: {variant:?}");
        }
        assert_eq!(variant_value("as"), None);
    }
}
