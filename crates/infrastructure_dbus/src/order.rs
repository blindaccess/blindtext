//! Byte order of a message, resolved by its first byte.

use crate::alignment::Alignment;
use crate::faults::ErrorCable;

/// Byte order of a message.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum OrderBytes {
    /// Flag `l`: the least significant byte first.
    Small,
    /// Flag `B`: the most significant byte first.
    Large,
}

impl OrderBytes {
    /// The order of this machine, which avoids converting when writing.
    pub const NATIVE: Self = if cfg!(target_endian = "big") {
        Self::Large
    } else {
        Self::Small
    };

    /// Interprets the first byte of a message.
    ///
    /// # Errors
    /// [`ErrorCable::MarcaOrdenInvalida`] si no es `l` ni `B`.
    pub const fn from_mark(mark: u8) -> Result<Self, ErrorCable> {
        match mark {
            b'l' => Ok(Self::Small),
            b'B' => Ok(Self::Large),
            _ => Err(ErrorCable::MarkOrderInvalidates { mark }),
        }
    }

    /// The first byte that a message carries in this order.
    #[must_use]
    pub const fn mark(self) -> u8 {
        match self {
            Self::Small => b'l',
            Self::Large => b'B',
        }
    }
}

/// A fixed-size number that travels according to the message's order.
pub(crate) trait Number: Copy {
    type Bytes: AsRef<[u8]> + for<'x> TryFrom<&'x [u8]>;
    const ALIGNMENT: Alignment;

    fn desde_bytes(bytes: Self::Bytes, order: OrderBytes) -> Self;
    fn a_bytes(self, order: OrderBytes) -> Self::Bytes;
}

macro_rules! implement_number {
    ($($value_type:ty => $alignment:ident),*) => {$(
        impl Number for $value_type {
            type Bytes = [u8; size_of::<$value_type>()];
            const ALIGNMENT: Alignment = Alignment::$alignment;

            #[inline]
            fn desde_bytes(bytes: Self::Bytes, order: OrderBytes) -> Self {
                match order {
                    OrderBytes::Small => Self::from_le_bytes(bytes),
                    OrderBytes::Large => Self::from_be_bytes(bytes),
                }
            }

            #[inline]
            fn a_bytes(self, order: OrderBytes) -> Self::Bytes {
                match order {
                    OrderBytes::Small => self.to_le_bytes(),
                    OrderBytes::Large => self.to_be_bytes(),
                }
            }
        }
    )*};
}

implement_number!(
    i16 => Two,
    u16 => Two,
    i32 => Four,
    u32 => Four,
    i64 => Eight,
    u64 => Eight,
    f64 => Eight
);

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn marks_round_trip() {
        for order in [OrderBytes::Small, OrderBytes::Large] {
            assert_eq!(OrderBytes::from_mark(order.mark()), Ok(order));
        }
    }

    #[test]
    fn number_preserves_requested_order() {
        assert_eq!(u16::desde_bytes([2, 1], OrderBytes::Small), 0x0102);
        assert_eq!(u16::desde_bytes([1, 2], OrderBytes::Large), 0x0102);
    }

    #[test]
    fn round_trip_number_works_in_both_orders() {
        for order in [OrderBytes::Small, OrderBytes::Large] {
            assert_eq!(i16::desde_bytes((-2_i16).a_bytes(order), order), -2);
            assert_eq!(u64::desde_bytes(7_u64.a_bytes(order), order), 7);
        }
        assert_eq!(0x0102_u16.a_bytes(OrderBytes::Small), [2, 1]);
        assert_eq!(0x0102_u16.a_bytes(OrderBytes::Large), [1, 2]);
    }

    #[test]
    fn native_backend_matches_platform() {
        let bytes = 0x0102_u16.to_ne_bytes();
        assert_eq!(u16::desde_bytes(bytes, OrderBytes::NATIVE), 0x0102);
    }
}
