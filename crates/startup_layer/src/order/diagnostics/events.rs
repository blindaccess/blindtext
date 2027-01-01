//! The options of the command that prints the events.

use clap::Args;
use messages::diagnostics::help as texts;

#[derive(Clone, Copy, Debug, Args)]
pub struct EventOptions {
    #[arg(long, help = texts::HELP_EVENTS_JSON)]
    pub json: bool,
    #[arg(long = "seconds", alias = "segundos", value_name = "N", help = texts::HELP_EVENTS_SECONDS)]
    pub seconds: Option<u64>,
    #[arg(long = "reregister", alias = "reregistrar", value_name = "N", help = texts::HELP_REREGISTER)]
    pub reregister: Option<u64>,
    #[arg(long = "enable-toolkit", alias = "activar-toolkit", help = messages::settings::HELP_ACTIVATE_TOOLKIT)]
    pub activate_toolkit: bool,
    #[arg(long = "preserve-settings", alias = "conservar-ajustes", requires = "activate_toolkit", help = messages::settings::HELP_PRESERVE_SETTINGS)]
    pub preserve_settings: bool,
}
