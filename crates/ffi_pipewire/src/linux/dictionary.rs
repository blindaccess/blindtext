//! Property dictionary lent to `PipeWire` to change a live stream.

use std::ffi::{CStr, c_char, c_int};
use std::mem;

use super::output_result::ErrorStream;

// `spa/utils/dict.h` of PipeWire 1.6.11. It borrows its strings.
#[repr(C)]
pub(super) struct ItemDictionary {
    keycode: *const c_char,
    value: *const c_char,
}

#[repr(C)]
pub(super) struct Dictionary {
    flags: u32,
    quantity: u32,
    items: *const ItemDictionary,
}

// Layout of the 64-bit ABI.
const _: () = {
    assert!(mem::size_of::<ItemDictionary>() == 16);
    assert!(mem::offset_of!(ItemDictionary, keycode) == 0);
    assert!(mem::offset_of!(ItemDictionary, value) == 8);
    assert!(mem::size_of::<Dictionary>() == 16);
    assert!(mem::offset_of!(Dictionary, flags) == 0);
    assert!(mem::offset_of!(Dictionary, quantity) == 4);
    assert!(mem::offset_of!(Dictionary, items) == 8);
};

// Lend the dictionary only during the synchronous native call.
pub(super) fn with_properties_awake(
    maintain: bool,
    refresh_configuration: impl FnOnce(&Dictionary) -> c_int,
) -> Result<(), ErrorStream> {
    let value = if maintain { c"true" } else { c"false" };
    let items = [
        ItemDictionary {
            keycode: c"node.always-process".as_ptr(),
            value: value.as_ptr(),
        },
        ItemDictionary {
            keycode: c"node.pause-on-idle".as_ptr(),
            value: c"true".as_ptr(),
        },
    ];
    let dictionary = Dictionary {
        flags: 0,
        quantity: 2,
        items: items.as_ptr(),
    };
    let outcome = refresh_configuration(&dictionary);
    if outcome < 0 {
        Err(ErrorStream::Operation(outcome))
    } else {
        Ok(())
    }
}

// Compare the properties of the stream with the requested ones.
pub(super) fn properties_awake_match(
    maintain: bool,
    mut coincides: impl FnMut(&CStr, &CStr) -> bool,
) -> bool {
    let anticipated = if maintain { c"true" } else { c"false" };
    coincides(c"node.always-process", anticipated) && coincides(c"node.pause-on-idle", c"true")
}

#[cfg(test)]
#[allow(unsafe_code)]
mod test_suite {
    use super::*;

    // Both keys are present, and a native error reaches the caller.
    #[test]
    fn wakeup_properties_have_both_keys_and_propagate_errors() {
        for maintain in [true, false] {
            let outcome = with_properties_awake(maintain, |dict| {
                assert_eq!((dict.flags, dict.quantity), (0, 2));
                // SAFETY: both entries and their strings live during this synchronous call.
                let items = unsafe { std::slice::from_raw_parts(dict.items, 2) };
                // SAFETY: each key and value comes from a static C literal.
                let strings: Vec<_> = items
                    .iter()
                    .map(|item| unsafe {
                        (CStr::from_ptr(item.keycode), CStr::from_ptr(item.value))
                    })
                    .collect();
                assert_eq!(strings[0].0, c"node.always-process");
                assert_eq!(strings[0].1, if maintain { c"true" } else { c"false" });
                assert_eq!(strings[1], (c"node.pause-on-idle", c"true"));
                if maintain { 1 } else { -22 }
            });
            if maintain {
                assert!(outcome.is_ok());
            } else {
                assert!(matches!(outcome, Err(ErrorStream::Operation(-22))));
            }
        }
    }

    // One matching value is not enough.
    #[test]
    fn local_check_requires_both_values() {
        for always in [c"true", c"false"] {
            for pause in [c"true", c"false"] {
                // the stream has these values, whatever is expected of them
                let has = |keycode: &CStr, anticipated: &CStr| {
                    let value = if keycode == c"node.always-process" {
                        always
                    } else {
                        assert_eq!(keycode, c"node.pause-on-idle");
                        pause
                    };
                    value == anticipated
                };
                for maintain in [false, true] {
                    let expected = (always == c"true") == maintain && pause == c"true";
                    assert_eq!(properties_awake_match(maintain, has), expected);
                }
            }
        }
    }
}
