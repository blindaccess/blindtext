//! Would orca start by itself when `screen-reader-enabled` is turned on? (f04.006)
//!
//! gnome-session reads the `autostart/*.desktop` entries: the user's entry overrides the system one
//! with the same name, and `Hidden=true` cancels it. Only `orca-autostart.desktop` is checked,
//! which carries `AutostartCondition=GSettings org.gnome.desktop.a11y.applications
//! screen-reader-enabled`.

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use application_layer::AutostartOrca;

const INPUT: &str = "autostart/orca-autostart.desktop";
/// A real autostart entry measures less than 1 KiB.
const MAXIMUM_INPUT: u64 = 64 * 1024;

/// Looks for the entry in the given configuration folders, the user's first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutostartOrcaXdg {
    folders: Vec<PathBuf>,
}

impl AutostartOrcaXdg {
    /// Folders in priority order (the user's, then the system ones).
    #[must_use]
    pub const fn with_folders(folders: Vec<PathBuf>) -> Self {
        Self { folders }
    }

    /// Session folders: `XDG_CONFIG_HOME` (or `~/.config`) and `XDG_CONFIG_DIRS` (or `/etc/xdg`).
    #[must_use]
    pub fn of_environment() -> Self {
        Self::of_variables(|name| env::var_os(name))
    }
}

impl AutostartOrcaXdg {
    // A path that is not absolute depends on where the reader was started, so it does not count.
    fn of_variables(variable: impl Fn(&str) -> Option<OsString>) -> Self {
        let absolute = |name| {
            let path = variable(name).map(PathBuf::from);
            path.filter(|path| path.is_absolute())
        };
        let own = absolute("XDG_CONFIG_HOME")
            .or_else(|| absolute("HOME").map(|home| home.join(".config")));
        let mut folders: Vec<_> = own.into_iter().collect();
        let listing = variable("XDG_CONFIG_DIRS").unwrap_or_default();
        let before = folders.len();
        folders.extend(env::split_paths(&listing).filter(|path| path.is_absolute()));
        if folders.len() == before {
            folders.push(PathBuf::from("/etc/xdg"));
        }
        Self { folders }
    }
}

impl AutostartOrca for AutostartOrcaXdg {
    fn orca_would_launch(&self) -> bool {
        for folder in &self.folders {
            let file_path = folder.join(INPUT);
            match read_input(&file_path) {
                // The first one that exists wins, even if the one below says otherwise.
                Some(contents_value) => return !is_hides(&contents_value),
                None => {
                    // If it exists but could not be read, Orca is assumed to start.
                    if file_path.exists() {
                        return true;
                    }
                }
            }
        }
        false
    }
}

fn read_input(file_path: &Path) -> Option<String> {
    let bytes = ffi_linux::read_regular(file_path, MAXIMUM_INPUT).ok()?;
    String::from_utf8(bytes).ok()
}

// Only the group of the desktop entry says whether it is hidden. Any other one is a note.
fn is_hides(contents_value: &str) -> bool {
    let mut is_entry = false;
    contents_value.lines().map(str::trim).any(|text_line| {
        if text_line.starts_with('[') {
            is_entry = text_line == "[Desktop Entry]";
        }
        let hidden = text_line.split_once('=').is_some_and(|(key, value)| {
            key.trim() == "Hidden" && value.trim().eq_ignore_ascii_case("true")
        });
        is_entry && hidden
    })
}

#[cfg(test)]
mod test_suite {
    use std::fs;

    use super::*;

    /// Single disposable folder; deleted when released.
    struct FileFolder(tempfile::TempDir);

    impl FileFolder {
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            fs::create_dir(folder.path().join("autostart")).unwrap();
            Self(folder)
        }

        fn path(&self) -> PathBuf {
            self.0.path().to_path_buf()
        }

        fn put(&self, contents_value: &str) {
            fs::write(self.0.path().join(INPUT), contents_value).unwrap();
        }
    }

    const ACTIVE_FLAG: &str = "[Desktop Entry]\nExec=orca\nAutostartCondition=GSettings org.gnome.desktop.a11y.applications screen-reader-enabled\n";

    // The folders that depend on where the reader was started are not looked at.
    #[test]
    fn only_absolute_folders_count() {
        let folders = |own: &str, listing: &str| {
            let of_name = |name: &str| match name {
                "XDG_CONFIG_HOME" => Some(own.into()),
                "HOME" => Some("/home/ana".into()),
                _ => Some(listing.into()),
            };
            AutostartOrcaXdg::of_variables(of_name).folders
        };
        let paths = |list: &[&str]| list.iter().map(PathBuf::from).collect::<Vec<_>>();
        assert_eq!(folders("/own", "/a::b:/c"), paths(&["/own", "/a", "/c"]));
        for relative in ["", "own"] {
            assert_eq!(
                folders(relative, relative),
                paths(&["/home/ana/.config", "/etc/xdg"])
            );
        }
    }

    #[test]
    fn missing_input_in_all_directories_does_not_start() {
        let empties = FileFolder::new();
        let thing = AutostartOrcaXdg::with_folders(vec![empties.path()]);
        assert!(!thing.orca_would_launch());
    }

    #[test]
    fn system_input_starts_orca() {
        let operating_system = FileFolder::new();
        operating_system.put(ACTIVE_FLAG);
        let user = FileFolder::new();
        let thing = AutostartOrcaXdg::with_folders(vec![user.path(), operating_system.path()]);
        assert!(thing.orca_would_launch());
    }

    #[test]
    fn user_hidden_true_setting_overrides_system_setting() {
        let operating_system = FileFolder::new();
        operating_system.put(ACTIVE_FLAG);
        let user = FileFolder::new();
        user.put("[Desktop Entry]\nHidden=true\n");
        let thing = AutostartOrcaXdg::with_folders(vec![user.path(), operating_system.path()]);
        assert!(!thing.orca_would_launch());
        user.put("[Desktop Entry]\nHidden = true\n");
        assert!(!thing.orca_would_launch());
        // another group of the same file says nothing of the entry
        for text in [
            format!("{ACTIVE_FLAG}\n[X-Backup]\nHidden=true\n"),
            format!("[X-Backup]\nHidden=true\n\n{ACTIVE_FLAG}"),
        ] {
            user.put(&text);
            assert!(thing.orca_would_launch());
        }
    }

    #[test]
    fn unreadable_entry_is_treated_as_active() {
        let folder = FileFolder::new();
        // A directory with the entry's name cannot be read as a file.
        fs::create_dir_all(folder.path().join(INPUT)).unwrap();
        let thing = AutostartOrcaXdg::with_folders(vec![folder.path()]);
        assert!(thing.orca_would_launch());
        // nor can one that is too long, although what it says would hide it
        let hidden = "[Desktop Entry]\nHidden=true\n";
        for (length, would_launch) in [(1 << 16, false), ((1 << 16) + 1, true)] {
            let folder = FileFolder::new();
            folder.put(&format!("{hidden}{}", "#".repeat(length - hidden.len())));
            let thing = AutostartOrcaXdg::with_folders(vec![folder.path()]);
            assert_eq!(thing.orca_would_launch(), would_launch);
        }
    }
}
