//! Role names for the braille line: the long one is the speech text; the short one is an
//! abbreviation specific to each role. The table is our own elaboration: orca's code is LGPL and is
//! not copied.

use crate::text_role;
use domain::{BrailleRoleStyle, Role};

/// Returns the role name for the braille line according to the chosen style.
///
/// `Long` reuses the speech text. `Short` returns a two-to-five-letter abbreviation, without
/// spaces, unique per role. The exceptions are the role pairs that speech already says the same way
/// (for example `Pane` and `WindowOfApplication`); this module's test lists them.
#[must_use]
pub const fn text_role_braille(role: Role, style: BrailleRoleStyle) -> &'static str {
    match style {
        BrailleRoleStyle::Long => text_role(role),
        BrailleRoleStyle::Short => abbreviation_short(role),
    }
}

/// Roles that at-spi defines today.
const ROLE_COUNT: usize = Role::Switch.number() as usize + 1;

/// Short abbreviation of each role.
const SHORT_NAMES: [(Role, &str); ROLE_COUNT] = [
    (Role::Invalid, "inv"),
    (Role::LabelOfShortcut, "etaj"),
    (Role::Alert, "alrt"),
    (Role::Animation, "anim"),
    (Role::Arrow, "flec"),
    (Role::Calendar, "cale"),
    (Role::Canvas, "lien"),
    (Role::CheckboxOfVerification, "cas"),
    (Role::ElementOfMenuWithCheckbox, "emcas"),
    (Role::ColorSelector, "colo"),
    (Role::HeaderOfColumn, "encol"),
    (Role::HeaderOfColumnOfTable, "encol"),
    (Role::FrameCombined, "comb"),
    (Role::EditorOfDate, "fecha"),
    (Role::IconOfDesktop, "iesc"),
    (Role::Desktop, "esc"),
    (Role::Dial, "dial"),
    (Role::Dialog, "dlg"),
    (Role::PanelOfFolders, "pcar"),
    (Role::AreaOfDrawing, "dibu"),
    (Role::SelectorOfFiles, "sarc"),
    (Role::Padding, "rell"),
    (Role::TraversableWithFocus, "recf"),
    (Role::SelectorOfSource, "sfue"),
    (Role::Pane, "vent"),
    (Role::WindowOfApplication, "vent"),
    (Role::PanelOfGlass, "pvid"),
    (Role::ContainerHtml, "html"),
    (Role::Icon, "icon"),
    (Role::AccessibleImage, "imag"),
    (Role::WindowInternal, "vint"),
    (Role::Caption, "etiq"),
    (Role::PanelInLayers, "pcap"),
    (Role::List, "list"),
    (Role::ElementOfList, "elis"),
    (Role::Menu, "menu"),
    (Role::BarOfMenus, "bmen"),
    (Role::ElementOfMenu, "emen"),
    (Role::PanelOfOptions, "popc"),
    (Role::Tab, "pest"),
    (Role::ListOfTabs, "lpes"),
    (Role::Panel, "pane"),
    (Role::FieldOfPassword, "pass"),
    (Role::MenuPopup, "memg"),
    (Role::BarOfProgress, "prog"),
    (Role::ControlButton, "boto"),
    (Role::ButtonOfOption, "bopc"),
    (Role::ElementOfMenuOfOption, "emop"),
    (Role::PanelRoot, "praiz"),
    (Role::HeaderOfRow, "enfil"),
    (Role::HeaderOfRowOfTable, "enfil"),
    (Role::BarOfDisplacement, "bdes"),
    (Role::PanelWithDisplacement, "pdes"),
    (Role::Separator, "sepa"),
    (Role::ControlSlider, "desl"),
    (Role::FieldNumeric, "cnum"),
    (Role::PanelDivided, "pdiv"),
    (Role::BarOfState, "best"),
    (Role::Grid, "tabl"),
    (Role::SpreadsheetCell, "celd"),
    (Role::ElementOfMenuDetachable, "emdes"),
    (Role::Terminal, "term"),
    (Role::TextContent, "txto"),
    (Role::ButtonOfToggle, "balt"),
    (Role::BarOfTools, "bher"),
    (Role::MessagePopup, "mens"),
    (Role::Tree, "arbo"),
    (Role::TableInTree, "tarb"),
    (Role::Unknown, "desc"),
    (Role::View, "vist"),
    (Role::Expanded, "exte"),
    (Role::Header, "enca"),
    (Role::Foot, "pie"),
    (Role::Paragraph, "parr"),
    (Role::Rule, "regl"),
    (Role::ApplicationInstance, "apli"),
    (Role::Autocomplete, "auto"),
    (Role::BarOfEdition, "bedi"),
    (Role::ObjectEmbedded, "oinc"),
    (Role::FieldOfText, "ctxt"),
    (Role::Graphic, "graf"),
    (Role::Legend, "leye"),
    (Role::DocumentText, "docu"),
    (Role::Title, "titu"),
    (Role::Page, "pagi"),
    (Role::Section, "secc"),
    (Role::ObjectRedundant, "ored"),
    (Role::InputForm, "form"),
    (Role::Link, "enla"),
    (Role::WindowOfMethodOfInput, "vmet"),
    (Role::Row, "fila"),
    (Role::ElementOfTree, "earb"),
    (Role::Spreadsheet, "hoja"),
    (Role::Presentation, "pres"),
    (Role::DocumentOfText, "dtxt"),
    (Role::DocumentWeb, "dweb"),
    (Role::Mail, "corr"),
    (Role::Comment, "come"),
    (Role::FrameOfList, "clis"),
    (Role::ObjectGroup, "grup"),
    (Role::MapOfImage, "mima"),
    (Role::Notification, "noti"),
    (Role::BarOfInformation, "binf"),
    (Role::BarOfLevel, "bniv"),
    (Role::BarOfTitle, "btit"),
    (Role::Quote, "cita"),
    (Role::Audio, "audi"),
    (Role::Video, "vide"),
    (Role::Definition, "defi"),
    (Role::Article, "arti"),
    (Role::PointOfReference, "pref"),
    (Role::Record, "regi"),
    (Role::Marquee, "marq"),
    (Role::Mathematics, "mate"),
    (Role::Rating, "cali"),
    (Role::Timer, "temp"),
    (Role::TextStatic, "test"),
    (Role::Fraction, "frac"),
    (Role::Root, "raiz"),
    (Role::Subscript, "subi"),
    (Role::Superscript, "supe"),
    (Role::ListOfDescriptions, "ldes"),
    (Role::WordForm, "tmin"),
    (Role::Description, "desp"),
    (Role::NoteToTheFoot, "napi"),
    (Role::TextDeleted, "teli"),
    (Role::TextInserted, "tins"),
    (Role::Highlighted, "resa"),
    (Role::Suggestion, "suge"),
    (Role::ButtonWithMenu, "bmnu"),
    (Role::Switch, "inte"),
];

/// The abbreviations by role number. A role without one, or with two, does not compile.
const SHORT_BY_NUMBER: [&str; ROLE_COUNT] = {
    let mut names = [""; ROLE_COUNT];
    let mut entry = 0;
    while entry < ROLE_COUNT {
        let (role, name) = SHORT_NAMES[entry];
        let number = role.number() as usize;
        assert!(names[number].is_empty() && !name.is_empty());
        names[number] = name;
        entry += 1;
    }
    names
};

/// Short abbreviation of a role; the ones of a later at-spi are said as unknown.
const fn abbreviation_short(role: Role) -> &'static str {
    let number = role.number() as usize;
    if number < ROLE_COUNT {
        SHORT_BY_NUMBER[number]
    } else {
        SHORT_BY_NUMBER[Role::Unknown.number() as usize]
    }
}

#[cfg(test)]
mod test_suite {
    use super::{abbreviation_short, text_role_braille};
    use crate::text_role;
    use domain::{BrailleRoleStyle, Role};

    /// Role pairs that share an abbreviation because speech says the same for both.
    const EXCEPTIONS: [(Role, Role); 4] = [
        (Role::Pane, Role::WindowOfApplication),
        (Role::HeaderOfColumn, Role::HeaderOfColumnOfTable),
        (Role::HeaderOfRow, Role::HeaderOfRowOfTable),
        (Role::Unknown, Role::NoRecognized(131)),
    ];

    fn roles() -> impl Iterator<Item = Role> {
        (0..=131).map(Role::from_value)
    }

    fn is_exception(a: Role, b: Role) -> bool {
        EXCEPTIONS
            .iter()
            .any(|(x, y)| (*x == a && *y == b) || (*x == b && *y == a))
    }

    #[test]
    fn all_roles_have_nonempty_long_and_short_speech_and_braille() {
        for role in roles() {
            assert_ne!(text_role(role), "", "voz vacía para {role:?}");
            assert_ne!(text_role_braille(role, BrailleRoleStyle::Long), "");
            assert_ne!(text_role_braille(role, BrailleRoleStyle::Short), "");
        }
    }

    #[test]
    fn length_is_speech_text_length() {
        for role in roles() {
            assert_eq!(
                text_role_braille(role, BrailleRoleStyle::Long),
                text_role(role)
            );
        }
    }

    #[test]
    fn short_abbreviations_have_two_to_five_letters_without_spaces() {
        for role in roles() {
            let short_value = abbreviation_short(role);
            let quantity = short_value.chars().count();
            assert!((2..=5).contains(&quantity), "{role:?}: {short_value:?}");
            assert!(
                short_value.chars().all(|c| c.is_ascii_lowercase()),
                "{role:?}: {short_value:?}"
            );
        }
    }

    #[test]
    fn short_abbreviations_are_not_repeated_except_declared_exceptions() {
        let all_items: Vec<Role> = roles().collect();
        for (item_index, a) in all_items.iter().enumerate() {
            for b in &all_items[item_index + 1..] {
                if abbreviation_short(*a) == abbreviation_short(*b) {
                    assert!(is_exception(*a, *b), "{a:?} y {b:?} comparten abreviatura");
                    assert_eq!(text_role(*a), text_role(*b));
                }
            }
        }
    }

    #[test]
    fn declared_exceptions_share_abbreviation_when_effective() {
        for (a, b) in EXCEPTIONS {
            assert_eq!(
                abbreviation_short(a),
                abbreviation_short(b),
                "{a:?} y {b:?}"
            );
        }
    }

    #[test]
    fn checkbox_has_its_short_abbreviation() {
        assert_eq!(
            text_role_braille(Role::CheckboxOfVerification, BrailleRoleStyle::Short),
            "cas"
        );
    }
}
