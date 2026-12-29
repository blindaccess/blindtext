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

const fn scale_up(rust: &'static str, read_from: &'static str, author: &'static str) -> Mapping {
    Mapping::ScaleUp {
        rust,
        read_from,
        author,
    }
}

/// Chooses the mapping of a single-type signature.
#[must_use]
pub fn map_values(signature: &str) -> Mapping {
    match signature {
        "y" => scale_up("u8", "read_byte", "write_byte"),
        "b" => scale_up("bool", "read_boolean", "write_boolean"),
        "n" => scale_up("i16", "read_i16", "write_i16"),
        "q" => scale_up("u16", "read_u16", "write_u16"),
        "i" => scale_up("i32", "read_i32", "write_i32"),
        "u" => scale_up("u32", "read_u32", "write_u32"),
        "x" => scale_up("i64", "read_i64", "write_i64"),
        "t" => scale_up("u64", "read_u64", "write_u64"),
        "d" => scale_up("f64", "read_double", "write_double"),
        "s" => Mapping::StringValue,
        "o" => Mapping::DirectoryPath,
        "g" => Mapping::MethodSignature,
        _ => Mapping::Raw,
    }
}

/// The `Amount` variant that the reader produces for a simple signature.
#[must_use]
pub fn variant_value(signature: &str) -> Option<&'static str> {
    Some(match signature {
        "y" => "Byte",
        "b" => "Boolean",
        "n" => "I16",
        "q" => "U16",
        "i" => "I32",
        "u" => "U32",
        "x" => "I64",
        "t" => "U64",
        "d" => "Double",
        "s" => "StringValue",
        "o" => "DirectoryPath",
        "g" => "MethodSignature",
        _ => return None,
    })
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
