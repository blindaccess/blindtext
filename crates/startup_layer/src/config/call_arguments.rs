//! syntax of `blindtext config` (f31.005), without logic.

use clap::{Args, Subcommand};

#[derive(Debug, Subcommand)]
pub enum ConfigCommand {
    #[command(name = "show", alias = "ver", about = messages::configuration::HELP_CONFIG_SEE)]
    See,
    #[command(name = "set", alias = "poner", about = messages::configuration::HELP_CONFIG_PUT)]
    Put(SetPreferenceArgs),
    #[command(name = "list", alias = "lista", about = messages::configuration::HELP_CONFIG_LIST)]
    List,
    // Import the default Orca profile unless the user selects another.
    #[command(name = "import-orca", about = messages::orca_import::HELP_IMPORT_ORCA)]
    ImportOrca {
        #[arg(default_value = "default", help = messages::orca_import::HELP_ORCA_PROFILE)]
        profile: String,
    },
}

#[derive(Debug, Args)]
pub struct SetPreferenceArgs {
    #[arg(value_name = "CLAVE", help = messages::configuration::HELP_KEY)]
    pub keycode: String,
    // a negative value has to reach validation, which is what explains the range
    #[arg(
        value_name = "VALOR",
        allow_hyphen_values = true,
        help = messages::configuration::HELP_VALUE
    )]
    pub input_value: String,
}
