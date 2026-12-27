//! Basic mitigation of the Manager's identity, only at open/control. It does not prove membership
//! of this session, nor remove PID reuse before opening procfs.

use std::fs::{File, Metadata};
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use thiserror::Error;

mod owner;
mod privileged;

pub(crate) use owner::TrustedOwner;

const EJECUTABLES_ALLOWED: [&str; 4] = [
    "/usr/bin/gnome-shell",
    "/usr/bin/kwin_wayland",
    EXPLICIT_CHORDS,
    "/usr/bin/niri",
];
// COSMIC grabs only the combinations it is told, not every key pressed with the reader key.
const EXPLICIT_CHORDS: &str = "/usr/bin/cosmic-comp";

#[derive(Debug, Error)]
pub enum ErrorIdentityCompositor {
    #[error("teclado.identidad_pid_cero")]
    PidInvalid,
    #[error("teclado.identidad_uid: esperado {anticipated}, recibido {delivered_value}")]
    Uid {
        anticipated: u32,
        delivered_value: u32,
    },
    #[error("teclado.identidad_proc")]
    Process(#[source] std::io::Error),
    #[error("teclado.identidad_ejecutable")]
    Executable(#[source] std::io::Error),
    #[error("teclado.identidad_ejecutable_no_permitido")]
    NoAllowed,
    #[error("teclado.identidad_ejecutable_reemplazado")]
    Replaced,
    #[error("teclado.identidad_proceso_cambiado")]
    ProcessChanged,
    #[error("teclado.identidad_credenciales_cambiadas")]
    CredentialsChanged,
    #[error("teclado.identidad_propietario_cambiado")]
    OwnerChanged,
}

pub(crate) struct CheckCompositor {
    procedure: File,
    // Missing when the kernel hides the executable of a privileged compositor.
    runnable: Option<File>,
    allowed_item: File,
    uid: u32,
    explicit_chords: bool,
}

impl CheckCompositor {
    pub(crate) fn open_resource(
        pid: u32,
        uid_bus: u32,
        uid_expected: u32,
    ) -> Result<Self, ErrorIdentityCompositor> {
        if pid == 0 {
            return Err(ErrorIdentityCompositor::PidInvalid);
        }
        check_uid(uid_bus, uid_expected)?;
        let procedure =
            File::open(format!("/proc/{pid}")).map_err(ErrorIdentityCompositor::Process)?;
        check_uid(
            procedure
                .metadata()
                .map_err(ErrorIdentityCompositor::Process)?
                .uid(),
            uid_expected,
        )?;
        // Keeping the directory pins the process for later queries.
        let mut explicit_chords = false;
        let (runnable, allowed_item) = match open_executable(&procedure) {
            Ok(runnable) => {
                let (file_path, allowed_item) = find_allowed(&runnable)?;
                explicit_chords = file_path == EXPLICIT_CHORDS;
                (Some(runnable), allowed_item)
            }
            Err(error) if hidden_executable(&error) => {
                privileged::check_process(&procedure)?;
                let file_path = Path::new(privileged::PRIVILEGED_COMPOSITOR);
                (None, open_allowed(file_path)?)
            }
            Err(error) => return Err(error),
        };
        let outcome = Self {
            procedure,
            runnable,
            allowed_item,
            uid: uid_expected,
            explicit_chords,
        };
        outcome.revalidate()?;
        Ok(outcome)
    }

    /// Whether this compositor needs every chord of the reader.
    pub(crate) const fn explicit_chords(&self) -> bool {
        self.explicit_chords
    }

    pub(crate) fn revalidate(&self) -> Result<(), ErrorIdentityCompositor> {
        check_uid(
            self.procedure
                .metadata()
                .map_err(ErrorIdentityCompositor::Process)?
                .uid(),
            self.uid,
        )?;
        let Some(runnable) = &self.runnable else {
            return self.revalidate_privileged();
        };
        let currently = open_executable(&self.procedure)?
            .metadata()
            .map_err(ErrorIdentityCompositor::Executable)?;
        let assigned_value = runnable
            .metadata()
            .map_err(ErrorIdentityCompositor::Executable)?;
        let allowed_item = self
            .allowed_item
            .metadata()
            .map_err(ErrorIdentityCompositor::Executable)?;
        if !file_trusted(&currently)
            || !file_trusted(&assigned_value)
            || !file_trusted(&allowed_item)
            || !same_object(&currently, &assigned_value)
            || !same_object(&assigned_value, &allowed_item)
        {
            return Err(ErrorIdentityCompositor::ProcessChanged);
        }
        Ok(())
    }

    // Repeat the checks that replace the hidden executable.
    fn revalidate_privileged(&self) -> Result<(), ErrorIdentityCompositor> {
        let allowed_item = self
            .allowed_item
            .metadata()
            .map_err(ErrorIdentityCompositor::Executable)?;
        if !file_trusted(&allowed_item) {
            return Err(ErrorIdentityCompositor::ProcessChanged);
        }
        privileged::check_process(&self.procedure)
    }
}

// Find the installed compositor that matches the running executable.
fn find_allowed(runnable: &File) -> Result<(&'static str, File), ErrorIdentityCompositor> {
    let current_item = runnable
        .metadata()
        .map_err(ErrorIdentityCompositor::Executable)?;
    // An update removes the file that the session still runs.
    if current_item.nlink() == 0 {
        return Err(ErrorIdentityCompositor::Replaced);
    }
    if !file_trusted(&current_item) {
        return Err(ErrorIdentityCompositor::NoAllowed);
    }
    for file_path in EJECUTABLES_ALLOWED {
        let Ok(file_item) = open_allowed(Path::new(file_path)) else {
            continue;
        };
        let auxiliary_data = file_item
            .metadata()
            .map_err(ErrorIdentityCompositor::Executable)?;
        if same_object(&current_item, &auxiliary_data) {
            return Ok((file_path, file_item));
        }
    }
    Err(ErrorIdentityCompositor::NoAllowed)
}

// Only a denied permission can mean a compositor with file capabilities.
fn hidden_executable(error: &ErrorIdentityCompositor) -> bool {
    matches!(error, ErrorIdentityCompositor::Executable(source)
        if source.kind() == std::io::ErrorKind::PermissionDenied)
}

fn check_uid(delivered_value: u32, anticipated: u32) -> Result<(), ErrorIdentityCompositor> {
    if delivered_value == anticipated {
        Ok(())
    } else {
        Err(ErrorIdentityCompositor::Uid {
            anticipated,
            delivered_value,
        })
    }
}

fn path_executable(procedure: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}/exe", procedure.as_raw_fd()))
}

fn open_executable(procedure: &File) -> Result<File, ErrorIdentityCompositor> {
    // Resolved through the live descriptor, without looking up the numeric PID again.
    File::open(path_executable(procedure)).map_err(ErrorIdentityCompositor::Executable)
}

fn same_object(one: &Metadata, other_item: &Metadata) -> bool {
    one.dev() == other_item.dev() && one.ino() == other_item.ino()
}

fn file_trusted(auxiliary_data: &Metadata) -> bool {
    auxiliary_data.is_file()
        && auxiliary_data.uid() == 0
        && auxiliary_data.mode() & 0o022 == 0
        && auxiliary_data.nlink() != 0
}

fn open_allowed(file_path: &Path) -> Result<File, ErrorIdentityCompositor> {
    let canonical_form = file_path
        .canonicalize()
        .map_err(ErrorIdentityCompositor::Executable)?;
    // Do not trust a root file inside a tree that another user can replace.
    for parent_node in file_path
        .ancestors()
        .skip(1)
        .chain(canonical_form.ancestors().skip(1))
    {
        let auxiliary_data = parent_node
            .metadata()
            .map_err(ErrorIdentityCompositor::Executable)?;
        if !auxiliary_data.is_dir()
            || auxiliary_data.uid() != 0
            || auxiliary_data.mode() & 0o022 != 0
        {
            return Err(ErrorIdentityCompositor::NoAllowed);
        }
    }
    let file_item = File::open(&canonical_form).map_err(ErrorIdentityCompositor::Executable)?;
    if !file_trusted(
        &file_item
            .metadata()
            .map_err(ErrorIdentityCompositor::Executable)?,
    ) {
        return Err(ErrorIdentityCompositor::NoAllowed);
    }
    Ok(file_item)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod test_suite {
    use super::*;

    #[test]
    fn rejects_zero_pid_and_mismatched_uid_before_opening_proc() {
        assert!(matches!(
            CheckCompositor::open_resource(0, 1000, 1000),
            Err(ErrorIdentityCompositor::PidInvalid)
        ));
        assert!(matches!(
            CheckCompositor::open_resource(1, 1001, 1000),
            Err(ErrorIdentityCompositor::Uid {
                anticipated: 1000,
                delivered_value: 1001
            })
        ));
    }

    #[test]
    fn test_binary_does_not_become_compositor_by_uid() {
        let uid = std::fs::metadata("/proc/self").unwrap().uid();
        assert!(matches!(
            CheckCompositor::open_resource(std::process::id(), uid, uid),
            Err(ErrorIdentityCompositor::NoAllowed)
        ));
    }

    #[test]
    fn fixed_proc_descriptor_inspects_same_object_as_self_exe() {
        let procedure = File::open("/proc/self").unwrap();
        let from_directory = open_executable(&procedure).unwrap().metadata().unwrap();
        let directo = File::open("/proc/self/exe").unwrap().metadata().unwrap();
        assert!(same_object(&from_directory, &directo));
        assert!(!same_object(
            &directo,
            &File::open("/dev/null").unwrap().metadata().unwrap()
        ));
    }
}
