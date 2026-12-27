//! Writes object searches into an AT-SPI collection.

use domain::Role;
use infrastructure_dbus::{DirectoryPath, ErrorCable, TypeUnique, Writer};

use crate::collection_set::{WORDS_ROLES, WORDS_STATES, write_words};
#[cfg(target_os = "linux")]
use crate::generated::constants::{
    METHOD_ORG_A11Y_ATSPI_COLLECTION_GET_MATCHES,
    METHOD_ORG_A11Y_ATSPI_COLLECTION_GET_MATCHES_FROM,
    METHOD_ORG_A11Y_ATSPI_COLLECTION_GET_MATCHES_TO,
};
use crate::generated::requests::{
    write_request_org_a11y_atspi_collection_get_matches,
    write_request_org_a11y_atspi_collection_get_matches_from,
    write_request_org_a11y_atspi_collection_get_matches_to,
};

const MATCH_ALL: i32 = 1;
const MATCH_ANY: i32 = 2;
const CANONICAL: u32 = 1;
const REVERSE_CANONICAL: u32 = 4;
const IN_ORDER: u32 = 2;
/// Matches that a provider returns at most. A list of this size may have been cut.
pub(crate) const COLLECTION_LIMIT: i32 = 512;

/// Starting point of the traversal the provider will do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollectionSearch<'a> {
    All,
    From(DirectoryPath<'a>),
    To(DirectoryPath<'a>),
}

/// Query for any of the supported roles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArgumentsCollection<'a> {
    pub search: CollectionSearch<'a>,
    pub roles: &'static [Role],
}

impl ArgumentsCollection<'_> {
    // Chooses the method that preserves the meaning of the traversal.
    #[cfg(target_os = "linux")]
    pub(crate) const fn member(self) -> &'static str {
        match self.search {
            CollectionSearch::All => METHOD_ORG_A11Y_ATSPI_COLLECTION_GET_MATCHES,
            CollectionSearch::From(_) => METHOD_ORG_A11Y_ATSPI_COLLECTION_GET_MATCHES_FROM,
            CollectionSearch::To(_) => METHOD_ORG_A11Y_ATSPI_COLLECTION_GET_MATCHES_TO,
        }
    }

    // Includes the initial path only in relative moves.
    pub(super) const fn signature(self) -> &'static [u8] {
        match self.search {
            CollectionSearch::All => b"(aiia{ss}iaiiasib)uib",
            CollectionSearch::From(_) => b"o(aiia{ss}iaiiasib)uuib",
            CollectionSearch::To(_) => b"o(aiia{ss}iaiiasib)uubib",
        }
    }

    // Uses the generated writer for the three Collection signatures.
    pub(super) fn author(self, output: &mut Writer<'_>) -> Result<(), ErrorCable> {
        let rule = |writer: &mut Writer<'_>| write_role_rule(writer, self.roles);
        match self.search {
            CollectionSearch::All => write_request_org_a11y_atspi_collection_get_matches(
                output,
                rule,
                CANONICAL,
                COLLECTION_LIMIT,
                true,
            ),
            CollectionSearch::From(path) => {
                write_request_org_a11y_atspi_collection_get_matches_from(
                    output, path, rule, CANONICAL, IN_ORDER, 1, true,
                )
            }
            CollectionSearch::To(path) => write_request_org_a11y_atspi_collection_get_matches_to(
                output,
                path,
                rule,
                REVERSE_CANONICAL,
                IN_ORDER,
                false,
                1,
                true,
            ),
        }
    }
}

// Encodes a rule that imposes roles and leaves the other criteria open.
fn write_role_rule(writer: &mut Writer<'_>, roles: &[Role]) -> Result<(), ErrorCable> {
    let words = role_words(roles)?;
    writer.open_structure()?;
    write_words(writer, &[0; WORDS_STATES])?;
    writer.write_i32(MATCH_ALL)?;
    unrestricted(writer, b"a{ss}")?;
    write_words(writer, &words)?;
    writer.write_i32(MATCH_ANY)?;
    unrestricted(writer, b"as")?;
    writer.write_boolean(false)?;
    writer.close_structure();
    Ok(())
}

// Sets the bit corresponding to each role sought.
fn role_words(roles: &[Role]) -> Result<[u32; WORDS_ROLES], ErrorCable> {
    let mut words = [0_u32; WORDS_ROLES];
    for role in roles {
        let index = role.input_value() as usize;
        let word = words
            .get_mut(index / 32)
            .ok_or(ErrorCable::OutsideOfRange {
                item_position: index,
                request: 1,
            })?;
        *word |= 1 << (index % 32);
    }
    Ok(words)
}

// Omits the restriction on attributes or interfaces.
fn unrestricted(writer: &mut Writer<'_>, signature: &[u8]) -> Result<(), ErrorCable> {
    let entry = TypeUnique::new_item(signature)?
        .element()
        .ok_or(ErrorCable::SignatureIncomplete)?;
    let mark = writer.open_list(entry)?;
    writer.close_list(mark)?;
    writer.write_i32(MATCH_ALL)
}
