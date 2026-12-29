//! Reads the answers about the parts of a notice.

use std::fmt::Write as _;
use std::ops::Range;

use domain::{Relation, Role, TextFixed};
use infrastructure_dbus::{Amount, MessageText};

use super::super::individual_query::{only_value, read_role};
use super::super::logical_parent::group_relation;
use super::super::object_child::names_object;
use super::super::related_name::copy_name;
use super::RequestNotification;
use crate::batch::reference;
use crate::service::ServiceMirror;

// Accept popup targets only within the provider that exposed the panel.
pub(super) fn has_popup_target(message: &MessageText<'_>, sender: &str, path: &str) -> bool {
    if message.masthead().data_fields.signature_body().bytes() != b"a(ua(so))" {
        return false;
    }
    let Some(Amount::List(relations)) = only_value(message) else {
        return false;
    };
    relations.filter_map(Result::ok).any(|relation| {
        let Some((kind, mut targets)) = group_relation(relation) else {
            return false;
        };
        kind == Relation::PopupOf.input_value()
            && targets.any(|target| {
                target
                    .ok()
                    .and_then(reference)
                    .is_some_and(|(bus, target)| {
                        bus == sender && target != path && names_object(target)
                    })
            })
    })
}

/// Verify that the root still has its role, and that any other part is known and is no password.
pub(super) fn can_read(message: &MessageText<'_>, root: Option<Role>) -> Option<bool> {
    let role = read_role(message)?;
    Some(root.map_or(!role.is_private(), |expected| role == expected))
}

// Keep only these names of a text, which are separated by commas.
pub(super) fn keep_names<'a, const N: usize>(
    text: &mut TextFixed<N>,
    names: impl Iterator<Item = &'a Range<usize>>,
) {
    let mut kept = TextFixed::<N>::new();
    for name in names {
        let name = text.as_str().get(name.clone()).unwrap_or_default();
        let name = name.trim_start_matches(", ");
        if !name.is_empty() {
            let separator = if kept.is_empty() { "" } else { ", " };
            let _ = write!(kept, "{separator}{name}");
        }
    }
    if kept.len() < text.len() {
        if text.trimmed() {
            kept.note_missing();
        }
        *text = kept;
    }
}

/// Adds each non-empty name to the text. Tells whether the answer could be read.
pub(in super::super) fn append_name<const N: usize>(
    message: &MessageText<'_>,
    text: &mut TextFixed<N>,
) -> bool {
    let mut name = TextFixed::<N>::new();
    if !copy_name(message, &mut name) {
        return false;
    }
    // half a number would look like another one
    name.drop_cut_word();
    let spoken = name.as_str().trim();
    if !spoken.is_empty() && !text.trimmed() {
        let separator = if text.is_empty() { "" } else { ", " };
        let _ = write!(text, "{separator}{spoken}");
        text.drop_cut_word();
        if name.trimmed() {
            text.note_missing();
        }
    }
    true
}

impl ServiceMirror {
    // Leave out the names of the parts that became private while the others were asked, and of all
    // that they have inside.
    pub(super) fn leave_private_parts<const N: usize>(
        &self,
        pending: &RequestNotification,
        text: &mut TextFixed<N>,
    ) {
        let bus = pending.sender.as_str();
        let is_private = |part: usize| {
            let path = pending.paths[part].as_str();
            self.mirror
                .took_private_role(pending.parts[part].role, bus, path)
        };
        let public = (0..pending.length)
            .filter(|&part| !pending.is_under(part, is_private))
            .map(|part| &pending.parts[part].name);
        keep_names(text, public);
    }
}
