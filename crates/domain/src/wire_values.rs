//! Enumerations whose numbers are the ones of the protocol, declared once.

/// Declares an enumeration with the number of each value on the wire, and reads it from there.
macro_rules! wire_values {
    ($(#[$notes:meta])* $name:ident { $($value:ident = $number:literal,)+ }) => {
        $(#[$notes])*
        ///
        /// the discriminant matches the value transmitted in the protocol.
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
        #[repr(u8)]
        pub enum $name {
            $($value = $number,)+
        }

        impl $name {
            /// converts a protocol value and rejects values outside the enumeration.
            #[must_use]
            pub const fn from_value(number: u32) -> Option<Self> {
                match number {
                    $($number => Some(Self::$value),)+
                    _ => None,
                }
            }
        }
    };
}

pub(crate) use wire_values;
