//! Where the file is: `$XDG_CONFIG_HOME/blindtext/config.toml`, or otherwise
//! `~/.config/blindtext/config.toml`.

use std::ffi::OsString;
use std::path::PathBuf;

/// The blindtext folder inside the configuration folder.
pub const FOLDER: &str = "blindtext";

/// The file name.
pub const FILE: &str = "config.toml";

/// The file path according to the two variables. As the XDG specification requires, a relative or
/// empty path does not count; without either one there is no path.
#[must_use]
pub fn path_file(xdg_config_home: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    Some(
        xdg_directory(xdg_config_home, home, ".config")?
            .join(FOLDER)
            .join(FILE),
    )
}

// Resolve the private data directory using the same absolute-path rule as configuration.
#[must_use]
pub fn data_directory(xdg_data_home: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    Some(xdg_directory(xdg_data_home, home, ".local/share")?.join(FOLDER))
}

// Accept an absolute XDG path or its absolute home-directory fallback.
fn xdg_directory(xdg: Option<OsString>, home: Option<OsString>, fallback: &str) -> Option<PathBuf> {
    xdg.map(PathBuf::from)
        .filter(|file_path| file_path.is_absolute())
        .or_else(|| {
            home.map(PathBuf::from)
                .filter(|file_path| file_path.is_absolute())
                .map(|file_path| file_path.join(fallback))
        })
}

/// The file path according to the process environment.
#[must_use]
pub fn path_of_environment() -> Option<PathBuf> {
    path_file(
        std::env::var_os("XDG_CONFIG_HOME"),
        std::env::var_os("HOME"),
    )
}

#[cfg(test)]
mod test_suite {
    use super::*;

    fn file_path(xdg: Option<&str>, home: Option<&str>) -> Option<PathBuf> {
        path_file(xdg.map(OsString::from), home.map(OsString::from))
    }

    #[test]
    fn xdg_config_home_takes_precedence_over_home() {
        assert_eq!(
            file_path(Some("/x/conf"), Some("/home/u")),
            Some(PathBuf::from("/x/conf/blindtext/config.toml"))
        );
    }

    #[test]
    fn without_xdg_uses_home_config() {
        assert_eq!(
            file_path(None, Some("/home/u")),
            Some(PathBuf::from("/home/u/.config/blindtext/config.toml"))
        );
    }

    #[test]
    fn relative_or_empty_xdg_path_is_ignored() {
        let expected_item = Some(PathBuf::from("/home/u/.config/blindtext/config.toml"));
        assert_eq!(file_path(Some("conf"), Some("/home/u")), expected_item);
        assert_eq!(file_path(Some(""), Some("/home/u")), expected_item);
    }

    #[test]
    fn no_routes_exist_when_none_are_usable() {
        assert_eq!(file_path(None, None), None);
        assert_eq!(file_path(Some("rel"), Some("")), None);
    }

    // Match the voice installer when the XDG data directory is replaced or invalid.
    #[test]
    fn data_directory_matches_voice_installation() {
        let home = || Some(OsString::from("/home/u"));
        assert_eq!(
            data_directory(Some(OsString::from("/x/data")), home()),
            Some(PathBuf::from("/x/data/blindtext"))
        );
        for xdg in [
            None,
            Some(OsString::from("relative")),
            Some(OsString::new()),
        ] {
            assert_eq!(
                data_directory(xdg, home()),
                Some(PathBuf::from("/home/u/.local/share/blindtext"))
            );
        }
        assert_eq!(data_directory(None, None), None);
    }
}
