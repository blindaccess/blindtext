//! The focused link's destination, read on request.

use std::fmt::{self, Write};

use domain::Role;

use crate::clipboard::text_shortened;
use crate::language::SessionLanguage;
use crate::speak_focus::write_focus;

/// What is known of a link.
#[derive(Clone, Copy, Debug)]
pub struct KnownLink<'a> {
    pub name: Option<&'a str>,
    /// The address, if the application gave it.
    pub uri: Option<&'a str>,
    /// The end of the address did not fit.
    pub shortened: bool,
}

/// Says the link with its destination; without a destination it says so, and outside a link it says
/// so.
///
/// # Errors
/// Propagates the buffer write error.
pub fn write_link_destination(
    destination: &mut impl Write,
    link: Option<KnownLink<'_>>,
    language: SessionLanguage,
) -> fmt::Result {
    let Some(link) = link else {
        return destination.write_str(language.text("Sin enlace", "Not on a link"));
    };
    write_focus(destination, link.name, Role::Link, language)?;
    destination.write_str(", ")?;
    match link.uri.map(str::trim).filter(|uri| !uri.is_empty()) {
        Some(uri) if link.shortened => {
            destination.write_str(uri)?;
            destination.write_str(text_shortened(language))
        }
        Some(uri) => destination.write_str(uri),
        // what did not fit may be the whole address
        None if link.shortened => {
            destination.write_str(language.text("destino demasiado largo", "destination too long"))
        }
        None => destination.write_str(language.text("sin destino", "no destination")),
    }
}

#[cfg(test)]
mod test_suite {
    use super::{KnownLink, write_link_destination};
    use crate::clipboard::text_shortened;
    use crate::language::SessionLanguage;

    fn link<'a>(name: &'a str, uri: Option<&'a str>, shortened: bool) -> KnownLink<'a> {
        KnownLink {
            name: Some(name),
            uri,
            shortened,
        }
    }

    // An address that lost its end is never said as if it were whole.
    #[test]
    fn a_shortened_address_says_so() {
        for (shortened, ending) in [
            (true, text_shortened(SessionLanguage::Spanish)),
            (false, "https://example.org/a"),
        ] {
            let mut output = String::new();
            let link = link("Inicio", Some("https://example.org/a"), shortened);
            write_link_destination(&mut output, Some(link), SessionLanguage::Spanish).unwrap();
            assert!(output.ends_with(ending), "{output}");
        }
    }

    // Blanks that fill the room do not mean that there is no address.
    #[test]
    fn an_unseen_address_is_not_missing() {
        for (uri, shortened, ending) in [("   ", true, "largo"), ("", false, "sin destino")] {
            let mut output = String::new();
            let known = link("Inicio", Some(uri), shortened);
            write_link_destination(&mut output, Some(known), SessionLanguage::Spanish).unwrap();
            assert!(output.ends_with(ending), "{output}");
        }
    }

    // Say the link with its destination, without one, and outside a link.
    #[test]
    fn says_the_destination_of_the_link() {
        let mut output = String::new();
        let known = link("Inicio", Some("https://example.org/"), false);
        write_link_destination(&mut output, Some(known), SessionLanguage::Spanish).unwrap();
        assert!(output.starts_with("Inicio, "), "{output}");
        assert!(output.ends_with(", https://example.org/"), "{output}");
        output.clear();
        let known = link("Ayuda", None, false);
        write_link_destination(&mut output, Some(known), SessionLanguage::English).unwrap();
        assert!(output.ends_with(", no destination"), "{output}");
        output.clear();
        write_link_destination(&mut output, None, SessionLanguage::Spanish).unwrap();
        assert_eq!(output, "Sin enlace");
    }
}
