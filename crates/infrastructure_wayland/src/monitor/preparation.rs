//! The conversation that prepares the watch, and who is trusted to serve it.

use std::net::Shutdown;
use std::os::unix::fs::MetadataExt;
use std::time::Instant;

use super::MonitorKeyboard;
use super::failures::{ErrorMonitorKeyboard, ErrorShutdownMonitor};
use super::owner_names::NameUniqueInline;
use super::requests::{SourceRpc, remaining};
use super::signals::NAME_MANAGER;
use crate::identity::{ErrorIdentityCompositor, TrustedOwner};
use crate::keyboard;
use infrastructure_dbus::{
    DataFields, DirectoryPath, MethodSignature, ObjectDiagnostic, OrderBytes, RequestBus,
    ResponseRequestName, WriterMessage, decode_response_empties, decode_response_get_name_owner,
    decode_response_hello, decode_response_ping, decode_response_request_name,
};

pub(super) const NAME_PERMISSION: &str = "org.gnome.Orca.KeyboardMonitor";
pub(super) const DO_NOT_QUEUE: u32 = 4;
pub(super) const MATCH_OWNER: &str = "type='signal',sender='org.freedesktop.DBus',path='/org/freedesktop/DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.freedesktop.a11y.Manager'";

impl MonitorKeyboard {
    pub(super) fn prepare(&mut self, upper_bound: Instant) -> Result<(), ErrorMonitorKeyboard> {
        self.administration(RequestBus::Hello, upper_bound, |correspondence| {
            decode_response_hello(correspondence)?;
            Ok(())
        })?;
        self.claim_permission(upper_bound)?;
        let asset_owner = self.find_owner(upper_bound)?;
        // Keep the process and executables open until the first Watch finishes.
        let identity = self.verify_identity_owner(&asset_owner, upper_bound)?;
        self.ping_owner(&asset_owner, upper_bound)?;
        let rule_set = keyboard::rule_events(asset_owner.spoken_text());
        self.administration(
            RequestBus::AddMatch(&rule_set),
            upper_bound,
            |correspondence| Ok(decode_response_empties(correspondence)?),
        )?;
        self.revalidate(&identity, upper_bound)?;
        self.watch_keyboard(&asset_owner, upper_bound)?;
        self.check_reception()
    }

    // The compositor only gives the keys to who has this name.
    pub(super) fn claim_permission(
        &mut self,
        upper_bound: Instant,
    ) -> Result<(), ErrorMonitorKeyboard> {
        let claimed = self.administration(
            RequestBus::RequestName(NAME_PERMISSION, DO_NOT_QUEUE),
            upper_bound,
            |correspondence| Ok(decode_response_request_name(correspondence)?),
        )?;
        match claimed {
            ResponseRequestName::OwnerPrimary => Ok(()),
            ResponseRequestName::Exists => Err(ErrorMonitorKeyboard::Busy),
            other_item => Err(ErrorMonitorKeyboard::NameUnexpected(other_item)),
        }
    }

    // Watches the owner of the manager before asking who it is, so that no change is missed.
    pub(super) fn find_owner(
        &mut self,
        upper_bound: Instant,
    ) -> Result<NameUniqueInline, ErrorMonitorKeyboard> {
        self.administration(
            RequestBus::AddMatch(MATCH_OWNER),
            upper_bound,
            |correspondence| Ok(decode_response_empties(correspondence)?),
        )?;
        let asset_owner = self.administration(
            RequestBus::GetNameOwner(NAME_MANAGER),
            upper_bound,
            |correspondence| {
                Ok(NameUniqueInline::new(decode_response_get_name_owner(
                    correspondence,
                )?)?)
            },
        )?;
        // The callback never writes the target nor waits for it to be published.
        self.current_status
            .asset_owner
            .set(asset_owner)
            .map_err(|_| ErrorMonitorKeyboard::Configuration)?;
        self.check_reception()?;
        Ok(asset_owner)
    }

    pub(super) fn ping_owner(
        &mut self,
        asset_owner: &NameUniqueInline,
        upper_bound: Instant,
    ) -> Result<(), ErrorMonitorKeyboard> {
        self.rpc(
            upper_bound,
            SourceRpc::Manager,
            |buffer_data, serial| {
                ObjectDiagnostic {
                    destination: Some(asset_owner.spoken_text()),
                    file_path: DirectoryPath::new(keyboard::PATH_MONITOR_KEYBOARD.as_bytes())?,
                }
                .ping(buffer_data, OrderBytes::Small, serial)
                .map(<[u8]>::len)
            },
            |correspondence| Ok(decode_response_ping(correspondence)?),
        )
    }

    pub(super) fn watch_keyboard(
        &mut self,
        asset_owner: &NameUniqueInline,
        upper_bound: Instant,
    ) -> Result<(), ErrorMonitorKeyboard> {
        self.rpc(
            upper_bound,
            SourceRpc::Manager,
            |buffer_data, serial| {
                let data_fields = DataFields::call_method(
                    Some(asset_owner.spoken_text()),
                    DirectoryPath::new(keyboard::PATH_MONITOR_KEYBOARD.as_bytes())?,
                    keyboard::INTERFACE_MONITOR_KEYBOARD,
                    "WatchKeyboard",
                    MethodSignature::EMPTIES,
                );
                WriterMessage::call_method(buffer_data, OrderBytes::Small, serial, &data_fields)?
                    .complete()
                    .map(<[u8]>::len)
            },
            |correspondence| Ok(decode_response_empties(correspondence)?),
        )
        .map_err(classify_error_watch)
    }

    // Basic mitigation: allowed binary of the same UID; it does not vouch for this session.
    pub(super) fn verify_identity_owner(
        &mut self,
        asset_owner: &NameUniqueInline,
        upper_bound: Instant,
    ) -> Result<TrustedOwner, ErrorMonitorKeyboard> {
        let uid_expected = std::fs::metadata("/proc/self")
            .map_err(|error| self.failure_identity(ErrorIdentityCompositor::Process(error)))?
            .uid();
        let credentials = self.query_credentials_owner(asset_owner, upper_bound)?;
        let identity =
            TrustedOwner::check(credentials, uid_expected, self.current_status.own_service)
                .map_err(|source_object| self.failure_identity(source_object))?;
        remaining(upper_bound)?;
        self.check_same_owner(asset_owner, credentials, upper_bound)?;
        self.revalidate(&identity, upper_bound)?;
        (self.current_status.explicit_chords).learn(identity.explicit_chords());
        Ok(identity)
    }

    // The process that was checked is still the one that owns the name.
    pub(super) fn check_same_owner(
        &mut self,
        asset_owner: &NameUniqueInline,
        credentials: (u32, u32),
        upper_bound: Instant,
    ) -> Result<(), ErrorMonitorKeyboard> {
        if self.query_credentials_owner(asset_owner, upper_bound)? != credentials {
            return Err(self.failure_identity(ErrorIdentityCompositor::CredentialsChanged));
        }
        if !self.owner_preserved(asset_owner, upper_bound)? {
            return Err(self.failure_identity(ErrorIdentityCompositor::OwnerChanged));
        }
        Ok(())
    }

    pub(super) fn revalidate(
        &mut self,
        identity: &TrustedOwner,
        upper_bound: Instant,
    ) -> Result<(), ErrorMonitorKeyboard> {
        identity
            .revalidate()
            .map_err(|source_object| self.failure_identity(source_object))?;
        remaining(upper_bound)?;
        self.check_reception()
    }

    pub(super) fn query_credentials_owner(
        &mut self,
        asset_owner: &NameUniqueInline,
        upper_bound: Instant,
    ) -> Result<(u32, u32), ErrorMonitorKeyboard> {
        let pid = self.administration(
            RequestBus::GetConnectionUnixProcessID(asset_owner.spoken_text()),
            upper_bound,
            |correspondence| {
                Ok(infrastructure_dbus::decode_response_credential_unix(
                    correspondence,
                )?)
            },
        )?;
        let uid = self.administration(
            RequestBus::GetConnectionUnixUser(asset_owner.spoken_text()),
            upper_bound,
            |correspondence| {
                Ok(infrastructure_dbus::decode_response_credential_unix(
                    correspondence,
                )?)
            },
        )?;
        self.check_reception()?;
        Ok((pid, uid))
    }

    pub(super) fn owner_preserved(
        &mut self,
        asset_owner: &NameUniqueInline,
        upper_bound: Instant,
    ) -> Result<bool, ErrorMonitorKeyboard> {
        let current_item = self.administration(
            RequestBus::GetNameOwner(NAME_MANAGER),
            upper_bound,
            |correspondence| {
                Ok(NameUniqueInline::new(decode_response_get_name_owner(
                    correspondence,
                )?)?)
            },
        )?;
        self.check_reception()?;
        Ok(current_item.spoken_text() == asset_owner.spoken_text())
    }

    pub(super) fn failure_identity(
        &mut self,
        source_object: ErrorIdentityCompositor,
    ) -> ErrorMonitorKeyboard {
        // Before publishing the rejection, request closing of its own socket exclusively.
        let close_out = self
            .close_out
            .upgrade()
            .map_or(Ok(()), |socket| socket.shutdown(Shutdown::Both))
            .err()
            .map(ErrorShutdownMonitor::from);
        self.unsuccessful = true;
        ErrorMonitorKeyboard::IdentityCompositor {
            source_object,
            close_out,
        }
    }
}

pub(super) fn classify_error_watch(error: ErrorMonitorKeyboard) -> ErrorMonitorKeyboard {
    match error {
        ErrorMonitorKeyboard::Remote(remote)
            if matches!(
                remote.object_name.as_str(),
                "org.freedesktop.DBus.Error.UnknownMethod"
                    | "org.freedesktop.DBus.Error.UnknownInterface"
                    | "org.freedesktop.DBus.Error.UnknownObject"
            ) =>
        {
            ErrorMonitorKeyboard::MonitorNoAvailable(remote)
        }
        other_item => other_item,
    }
}
