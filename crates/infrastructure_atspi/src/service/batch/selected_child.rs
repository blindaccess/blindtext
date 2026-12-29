//! Queries the selected child of an object whose selection changed.

use application_layer::queries::{ChosenChildQueries, QueryRefusal, Search};
use std::fmt::Write as _;

use domain::{ReferenceObject, Role, TextFixed};

use crate::batch::{ArgumentsBatch, Query};
use crate::generated::constants::{
    INTERFACE_ORG_A11Y_ATSPI_SELECTION, METHOD_ORG_A11Y_ATSPI_SELECTION_GET_SELECTED_CHILD,
};
use crate::service::ServiceMirror;

use super::CAPACITY_REFERENCE;
use super::hyperlink::read_path;
use super::individual_query::{EndIndividual, MethodIndividual, RequestIndividual, role_of};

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

impl ChosenChildQueries for ServiceMirror {
    type Question = RequestSelectedChild;

    fn start_browser_selection(
        &mut self,
        request: &mut RequestSelectedChild,
        parent: ReferenceObject<'_>,
        roles: &'static [Role],
    ) -> Result<(), QueryRefusal> {
        let mut path = TextFixed::new();
        let _ = path.write_str(parent.file_path);
        if path.trimmed() {
            return Err(QueryRefusal::Omitted);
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

    fn start_selected_child(
        &mut self,
        request: &mut RequestSelectedChild,
        parent: ReferenceObject<'_>,
        index: i32,
    ) -> Result<(), QueryRefusal> {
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

    fn advance_selected_child(
        &mut self,
        request: &mut RequestSelectedChild,
        bus: &str,
        path: &mut TextFixed<CAPACITY_REFERENCE>,
    ) -> Result<Search, QueryRefusal> {
        if let Some(parent) = request.pending_parent {
            return self.advance_owner(request, bus, &parent);
        }
        let end = self.advance_individual(&mut request.request, |message| {
            read_path(message, bus, path)
        })?;
        Ok(match end {
            EndIndividual::InProgress => Search::Pending,
            EndIndividual::Response(Some(true)) => Search::Found,
            EndIndividual::Response(Some(false)) => Search::Nothing,
            _ => Search::Unavailable,
        })
    }

    fn cancel_selected_child(&mut self, request: &mut RequestSelectedChild) {
        request.pending_parent = None;
        self.cancel_individual(&mut request.request);
    }
}

impl ServiceMirror {
    // Ask for the choice of an owner once its role has come. Those of unrelated web controls are
    // ignored.
    fn advance_owner(
        &mut self,
        request: &mut RequestSelectedChild,
        bus: &str,
        parent: &AskedOwner,
    ) -> Result<Search, QueryRefusal> {
        match self.advance_individual(&mut request.request, role_of)? {
            EndIndividual::InProgress => Ok(Search::Pending),
            EndIndividual::Response(role) if parent.roles.contains(&role) => {
                let owner = ReferenceObject {
                    sender: bus,
                    file_path: parent.path.as_str(),
                };
                self.start_selected_child(request, owner, 0)?;
                Ok(Search::Pending)
            }
            _ => Ok(Search::Unavailable),
        }
    }
}
