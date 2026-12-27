//! decisions about the direct connection to an application, without talking to anyone.
//!
//! `Application.GetApplicationBusAddress` returns the address of the application's own socket. if
//! it is the same as the bus, or is empty, there is no direct connection to open.

use thiserror::Error;

/// variable that turns off direct connections: a number greater than zero disables them, as in
/// libatspi and atk-adaptor.
pub const VARIABLE_DISABLE_DIRECT: &str = "ATSPI_DISABLE_P2P";

/// `true` if the value of `ATSPI_DISABLE_P2P` turns off direct connections. an absent, empty or
/// non-positive-integer value leaves them on.
#[must_use]
pub fn direct_disabled(input_value: Option<&str>) -> bool {
    input_value
        .and_then(|spoken_text| spoken_text.trim().parse::<i64>().ok())
        .is_some_and(|number| number > 0)
}

/// why a direct connection was not opened.
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum ReasonWithoutDirect {
    #[error("las conexiones directas están desactivadas")]
    Disabled,
    #[error("la aplicación no informa una dirección propia")]
    WithoutDirection,
    #[error("la dirección de la aplicación es la del bus")]
    SameBus,
}

/// decides whether a direct connection must be opened to the address the application reported.
///
/// # Errors
/// the reason why it is not opened.
pub fn decide_direct(
    disabled_items: bool,
    direction_application: &str,
    bus_address: &str,
) -> Result<(), ReasonWithoutDirect> {
    if disabled_items {
        return Err(ReasonWithoutDirect::Disabled);
    }
    let direction_value = direction_application.trim();
    if direction_value.is_empty() {
        return Err(ReasonWithoutDirect::WithoutDirection);
    }
    if direction_value == bus_address.trim() {
        return Err(ReasonWithoutDirect::SameBus);
    }
    Ok(())
}

#[cfg(test)]
mod test_suite {
    use super::*;

    #[test]
    fn atspi_disable_p2p_disables_only_for_positive_integer() {
        assert!(direct_disabled(Some("1")));
        assert!(direct_disabled(Some(" 2 ")));
        assert!(!direct_disabled(Some("0")));
        assert!(!direct_disabled(Some("-1")));
        assert!(!direct_disabled(Some("")));
        assert!(!direct_disabled(Some("si")));
        assert!(!direct_disabled(None));
    }

    #[test]
    fn direct_connection_opens_only_for_own_address() {
        let bus = "unix:path=/run/user/1000/at-spi/bus_0,guid=aa";
        let own_property = "unix:path=/tmp/dbus-XYZ,guid=bb";
        assert_eq!(decide_direct(false, own_property, bus), Ok(()));
        assert_eq!(
            decide_direct(true, own_property, bus),
            Err(ReasonWithoutDirect::Disabled)
        );
        assert_eq!(
            decide_direct(false, "", bus),
            Err(ReasonWithoutDirect::WithoutDirection)
        );
        assert_eq!(
            decide_direct(false, bus, bus),
            Err(ReasonWithoutDirect::SameBus)
        );
    }
}
