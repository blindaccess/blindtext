//! The options of the command that prints the events.

use clap::Args;

#[derive(Clone, Copy, Debug, Args)]
pub struct EventOptions {
    /// one json line per event, instead of text.
    #[arg(long)]
    pub json: bool,
    /// ends on its own after these seconds. without this it runs until a signal is received.
    #[arg(long = "seconds", alias = "segundos", value_name = "N")]
    pub seconds: Option<u64>,
    /// registers the events again (deregister and register) N seconds after starting, to test
    /// whether at-spi delivers the properties to already-open applications.
    #[arg(long = "reregister", alias = "reregistrar", value_name = "N")]
    pub reregister: Option<u64>,
    #[arg(long = "enable-toolkit", alias = "activar-toolkit", help = messages::settings::HELP_ACTIVATE_TOOLKIT)]
    pub activate_toolkit: bool,
    #[arg(long = "preserve-settings", alias = "conservar-ajustes", requires = "activate_toolkit", help = messages::settings::HELP_PRESERVE_SETTINGS)]
    pub preserve_settings: bool,
}
