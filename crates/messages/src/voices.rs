//! What is said about the voices that the user adds.

use domain::{ReaderVoice, VoiceName};

use crate::language::SessionLanguage;

/// What a voice lacks to be used.
#[derive(Clone, Copy, Debug)]
pub enum VoiceLack<'a> {
    File(&'a str),
    Language(&'a str),
    Damaged,
    /// There is no space to unpack it.
    Room,
    /// Its folder or its file cannot be used.
    Permission,
    /// It could not be unpacked, for another reason.
    Unpacked,
    /// A file has the name of its folder.
    Place,
    Unsupported,
    /// Its name does not fit in the preferences.
    Name,
}

/// Said by a voice as soon as it is chosen.
#[must_use]
pub fn chosen(voice: &ReaderVoice, language: SessionLanguage) -> String {
    let name = match voice {
        ReaderVoice::Espeak => "eSpeak",
        ReaderVoice::Daniela => "Daniela",
        ReaderVoice::Mixed => language.text("mixta", "mixed"),
        ReaderVoice::Rhvoice => "RHVoice",
        ReaderVoice::Installed(name) => name.as_text(),
    };
    format!("{} {name}.", language.text("Voz", "Voice"))
}

/// Said by eSpeak when it speaks in the place of the chosen voice, because of the speed.
#[must_use]
pub fn too_slow(voice: &ReaderVoice, language: SessionLanguage) -> String {
    let instead = language.text(
        "A esta velocidad habla eSpeak en su lugar.",
        "At this speed eSpeak speaks instead.",
    );
    format!("{} {instead}", chosen(voice, language))
}

/// Said at startup when the chosen voice could not be loaded.
#[must_use]
pub fn unavailable(name: &VoiceName, language: SessionLanguage) -> String {
    let name = name.as_text();
    match language {
        SessionLanguage::Spanish => {
            format!("Lector activo. La voz {name} no se pudo cargar. El lector habla con eSpeak.")
        }
        SessionLanguage::English => {
            format!("Screen reader active. The voice {name} could not be loaded. Using eSpeak.")
        }
    }
}

/// Why a voice of the folder cannot be chosen.
#[must_use]
pub fn incomplete(name: &str, lack: VoiceLack<'_>, language: SessionLanguage) -> String {
    match language {
        SessionLanguage::Spanish => incomplete_in_spanish(name, lack),
        SessionLanguage::English => incomplete_in_english(name, lack),
    }
}

fn incomplete_in_spanish(name: &str, lack: VoiceLack<'_>) -> String {
    match lack {
        VoiceLack::File(file) => format!("A la voz {name} le falta el archivo {file}."),
        VoiceLack::Language(spoken) => {
            format!("A la voz {name} le falta el idioma {spoken} de RHVoice.")
        }
        VoiceLack::Damaged => {
            format!("El archivo de la voz {name} está incompleto o dañado. Bajalo otra vez.")
        }
        VoiceLack::Room => format!(
            "No pude descomprimir la voz {name}, porque no hay espacio en el disco. Liberá espacio y probá de nuevo."
        ),
        VoiceLack::Permission => format!(
            "No pude descomprimir la voz {name}, porque no tengo permiso. Revisá los permisos del archivo y de su carpeta."
        ),
        VoiceLack::Unpacked => format!(
            "No pude descomprimir la voz {name}. El archivo puede estar bien: probá de nuevo."
        ),
        VoiceLack::Place => format!(
            "No pude descomprimir la voz {name}, porque al lado hay un archivo que se llama igual. Cambiale el nombre a ese archivo."
        ),
        VoiceLack::Unsupported => {
            format!("La voz {name} es de un tipo que el lector no conoce.")
        }
        VoiceLack::Name => format!(
            "El nombre de la voz {name} es muy largo, o es el de un motor. Si es de Piper, ponele a sus archivos uno más corto."
        ),
    }
}

fn incomplete_in_english(name: &str, lack: VoiceLack<'_>) -> String {
    match lack {
        VoiceLack::File(file) => format!("The voice {name} lacks the file {file}."),
        VoiceLack::Language(spoken) => {
            format!("The voice {name} lacks the RHVoice language {spoken}.")
        }
        VoiceLack::Damaged => {
            format!("The file of the voice {name} is incomplete or damaged. Download it again.")
        }
        VoiceLack::Room => format!(
            "The voice {name} could not be unpacked, because the disk is full. Free some space and try again."
        ),
        VoiceLack::Permission => format!(
            "The voice {name} could not be unpacked, because I have no permission. Check the permissions of the file and of its folder."
        ),
        VoiceLack::Unpacked => {
            format!("The voice {name} could not be unpacked. The file may be right: try again.")
        }
        VoiceLack::Place => format!(
            "The voice {name} could not be unpacked, because there is a file with the same name beside it. Rename that file."
        ),
        VoiceLack::Unsupported => {
            format!("The voice {name} is of a kind that the reader does not know.")
        }
        VoiceLack::Name => format!(
            "The name of the voice {name} is too long, or is the one of an engine. If it is of Piper, give its files a shorter one."
        ),
    }
}

/// Said when eSpeak did not take a setting and goes on with the one that it had.
#[must_use]
pub const fn setting_lost(language: SessionLanguage) -> &'static str {
    language.text(
        "No se pudo aplicar la velocidad elegida.",
        "The chosen speed could not be applied.",
    )
}

/// Said when there is nothing to change to.
#[must_use]
pub const fn no_other(language: SessionLanguage) -> &'static str {
    language.text(
        "No hay otra voz. Para agregar una, dejá su archivo en la carpeta BlindText de tu carpeta personal.",
        "There is no other voice. To add one, leave its file in the BlindText folder of your home folder.",
    )
}

/// Said when the key is pressed again while the folder is still being read.
#[must_use]
pub const fn still_looking(language: SessionLanguage) -> &'static str {
    language.text(
        "Todavía estoy buscando las voces.",
        "Still looking for the voices.",
    )
}

/// Said when the reader is measuring something, and its voice has to stay.
#[must_use]
pub const fn not_in_a_diagnostic(language: SessionLanguage) -> &'static str {
    language.text(
        "En un diagnóstico no se puede cambiar la voz.",
        "The voice cannot be changed in a diagnostic.",
    )
}

/// Said when the preferences file did not accept the voice.
#[must_use]
pub const fn not_saved(language: SessionLanguage) -> &'static str {
    language.text(
        "No pude guardar la voz elegida.",
        "The chosen voice could not be saved.",
    )
}

/// The answer to a name that no voice has, with the names that there are.
#[must_use]
pub fn unknown(name: &str, others: &[&str], language: SessionLanguage) -> String {
    let others = others.join(", ");
    match language {
        SessionLanguage::Spanish => format!("No hay una voz {name}. Las que hay son: {others}."),
        SessionLanguage::English => format!("There is no voice {name}. The voices are: {others}."),
    }
}

/// How the rule of the preference names the voices of the folder.
#[must_use]
pub const fn name_of_another(language: SessionLanguage) -> &'static str {
    language.text(
        "el nombre de una voz de tu carpeta BlindText",
        "the name of a voice in your BlindText folder",
    )
}
