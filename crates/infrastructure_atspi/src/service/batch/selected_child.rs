//! Queries the selected child of an object whose selection changed.

use std::fmt::Write as _;

use domain::{Role, TextFixed};

use crate::batch::{ArgumentsBatch, Query};
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_SELECTION, METHOD_ORG_A11Y_ATSPI_SELECTION_GET_SELECTED_CHILD,
};
use crate::input_event::ReferenceObject;
use crate::service::{ErrorService, ServiceMirror};

use super::CAPACITY_REFERENCE;
use super::hyperlink::read_path;
use super::individual_query::{EndIndividual, MethodIndividual, RequestIndividual, role_of};

pub enum SelectedChildReply {
    Pending,
    Found,
    /// The owner answered that nothing is chosen.
    Nothing,
    Unavailable,
}

/// The owner of a choice whose role was asked, and the roles that are followed.
#[derive(Clone, Copy)]
struct AskedOwner {
    path: TextFixed<CAPACITY_REFERENCE>,
    roles: &'static [Role],
}

pub struct RequestSelectedChild {
    request: RequestIndividual,
    pending_parent: Option<AskedOwner>,
}

impl Default for RequestSelectedChild {
    fn default() -> Self {
        Self::new()
    }
}

impl RequestSelectedChild {
    /// Prepares a query with no active connection.
    #[must_use]
    pub fn new() -> Self {
        Self {
            request: RequestIndividual::new(),
            pending_parent: None,
        }
    }
}

impl ServiceMirror {
    /// Ask what a browser container outside the focus is, and for its choice if it has one of the
    /// roles.
    /// # Errors
    /// The path is too long or the provider is unavailable.
    pub fn start_browser_selection(
        &mut self,
        request: &mut RequestSelectedChild,
        parent: ReferenceObject<'_>,
        roles: &'static [Role],
    ) -> Result<(), ErrorService> {
        let mut path = TextFixed::new();
        let _ = path.write_str(parent.file_path);
        if path.trimmed() {
            return Err(ErrorService::Omitted);
        }
        self.start_individual(
            &mut request.request,
            parent.sender,
            parent.file_path,
            Query::Role,
        )?;
        request.pending_parent = Some(AskedOwner { path, roles });
        Ok(())
    }

    /// Requests the first selected child of an object with selection.
    /// # Errors
    /// The application disappeared or the bus rejected the request.
    pub fn start_selected_child(
        &mut self,
        request: &mut RequestSelectedChild,
        parent: ReferenceObject<'_>,
        index: i32,
    ) -> Result<(), ErrorService> {
        request.pending_parent = None;
        self.send_individual(
            &mut request.request,
            parent,
            MethodIndividual {
                interface: INTERFACE_ORG_A11Y_ATSPI_SELECTION,
                member: METHOD_ORG_A11Y_ATSPI_SELECTION_GET_SELECTED_CHILD,
                call_arguments: ArgumentsBatch::Integer(index),
            },
        )
    }

    /// Copies a reference that stays within the parent's application.
    /// # Errors
    /// The connection closed during the query.
    pub fn advance_selected_child(
        &mut self,
        request: &mut RequestSelectedChild,
        bus: &str,
        path: &mut TextFixed<CAPACITY_REFERENCE>,
    ) -> Result<SelectedChildReply, ErrorService> {
        if let Some(parent) = request.pending_parent {
            return self.advance_owner(request, bus, &parent);
        }
        let end = self.advance_individual(&mut request.request, |message| {
            read_path(message, bus, path)
        })?;
        Ok(match end {
            EndIndividual::InProgress => SelectedChildReply::Pending,
            EndIndividual::Response(Some(true)) => SelectedChildReply::Found,
            EndIndividual::Response(Some(false)) => SelectedChildReply::Nothing,
            _ => SelectedChildReply::Unavailable,
        })
    }

    // Ask for the choice of an owner once its role has come. Those of unrelated web controls are
    // ignored.
    fn advance_owner(
        &mut self,
        request: &mut RequestSelectedChild,
        bus: &str,
        parent: &AskedOwner,
    ) -> Result<SelectedChildReply, ErrorService> {
        match self.advance_individual(&mut request.request, role_of)? {
            EndIndividual::InProgress => Ok(SelectedChildReply::Pending),
            EndIndividual::Response(role) if parent.roles.contains(&role) => {
                let owner = ReferenceObject {
                    sender: bus,
                    file_path: parent.path.as_str(),
                };
                self.start_selected_child(request, owner, 0)?;
                Ok(SelectedChildReply::Pending)
            }
            _ => Ok(SelectedChildReply::Unavailable),
        }
    }

    /// Cancels the query that another change made stale.
    pub fn cancel_selected_child(&mut self, request: &mut RequestSelectedChild) {
        request.pending_parent = None;
        self.cancel_individual(&mut request.request);
    }
}
