//! Describe the objects and methods available to session automation.

use std::fmt::Write as _;

const INTROSPECTABLE: &str = "org.freedesktop.DBus.Introspectable";
const PEER: &str = "org.freedesktop.DBus.Peer";
const ROOT_PATH: &[u8] = b"/ar/blindtext/Reader";
const SPEECH_PATH: &[u8] = b"/ar/blindtext/Reader/Speech";
const SESSION_PATH: &[u8] = b"/ar/blindtext/Reader/Session";
const PREFERENCES_PATH: &[u8] = b"/ar/blindtext/Reader/Preferences";

// Shared names keep introspection and command dispatch in agreement.
#[derive(Clone, Copy)]
pub(super) enum ControlMethod {
    Ping,
    Introspect,
    GetVersion,
    PresentMessage,
    Quit,
    ReloadPreferences,
}

impl ControlMethod {
    // Give each method its D-Bus member name.
    fn name(self) -> &'static str {
        match self {
            Self::Ping => "Ping",
            Self::Introspect => "Introspect",
            Self::GetVersion => "GetVersion",
            Self::PresentMessage => "PresentMessage",
            Self::Quit => "Quit",
            Self::ReloadPreferences => "ReloadPreferences",
        }
    }

    // Describe the actual input and output values of each call.
    fn arguments(self) -> &'static str {
        match self {
            Self::Ping => "",
            Self::Introspect => r#"<arg name="xml" type="s" direction="out"/>"#,
            Self::GetVersion => r#"<arg name="version" type="s" direction="out"/>"#,
            Self::PresentMessage => concat!(
                r#"<arg name="message" type="s" direction="in"/>"#,
                r#"<arg name="accepted" type="b" direction="out"/>"#,
            ),
            Self::Quit | Self::ReloadPreferences => {
                r#"<arg name="accepted" type="b" direction="out"/>"#
            }
        }
    }
}

// Route calls through the root object or a narrowly scoped module.
#[derive(Clone, Copy)]
pub(super) enum ControlObject {
    Reader,
    Speech,
    Session,
    Preferences,
}

impl ControlObject {
    // Look up an object by its exact path on the bus.
    pub(super) fn at(path: &[u8]) -> Option<Self> {
        match path {
            ROOT_PATH => Some(Self::Reader),
            SPEECH_PATH => Some(Self::Speech),
            SESSION_PATH => Some(Self::Session),
            PREFERENCES_PATH => Some(Self::Preferences),
            _ => None,
        }
    }

    // Match only the module's public methods and the standard D-Bus interfaces.
    pub(super) fn method(self, interface: &[u8], member: &[u8]) -> Option<ControlMethod> {
        [
            (self.interface(), self.methods()),
            (INTROSPECTABLE, &[ControlMethod::Introspect]),
            (PEER, &[ControlMethod::Ping]),
        ]
        .into_iter()
        .find(|(name, _)| name.as_bytes() == interface)?
        .1
        .iter()
        .copied()
        .find(|method| method.name().as_bytes() == member)
    }

    // List the object's methods and let clients discover the child modules.
    pub(super) fn introspection(self) -> String {
        let mut xml = String::from("<node>");
        write_interface(&mut xml, self.interface(), self.methods());
        write_interface(&mut xml, INTROSPECTABLE, &[ControlMethod::Introspect]);
        write_interface(&mut xml, PEER, &[ControlMethod::Ping]);
        if matches!(self, Self::Reader) {
            xml.push_str(
                r#"<node name="Speech"/><node name="Session"/><node name="Preferences"/>"#,
            );
        }
        xml.push_str("</node>");
        xml
    }

    // Keep root calls available alongside the modular interfaces.
    fn methods(self) -> &'static [ControlMethod] {
        use ControlMethod::{GetVersion, PresentMessage, Quit, ReloadPreferences};
        match self {
            Self::Reader => &[GetVersion, PresentMessage, Quit, ReloadPreferences],
            Self::Speech => &[PresentMessage],
            Self::Session => &[GetVersion, Quit],
            Self::Preferences => &[ReloadPreferences],
        }
    }

    // Give each object its qualified interface name.
    pub(super) fn interface(self) -> &'static str {
        match self {
            Self::Reader => super::reader_ownership::READER_NAME,
            Self::Speech => "ar.blindtext.Reader.Speech",
            Self::Session => "ar.blindtext.Reader.Session",
            Self::Preferences => "ar.blindtext.Reader.Preferences",
        }
    }
}

// Write introspection XML from the same methods used to dispatch calls.
fn write_interface(xml: &mut String, interface: &str, methods: &[ControlMethod]) {
    let _ = write!(xml, r#"<interface name="{interface}">"#);
    for method in methods {
        let _ = write!(
            xml,
            r#"<method name="{}">{}</method>"#,
            method.name(),
            method.arguments(),
        );
    }
    xml.push_str("</interface>");
}
