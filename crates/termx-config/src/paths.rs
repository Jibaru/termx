//! Where the configuration lives.
//!
//! | Platform      | Folder                                             |
//! | ------------- | -------------------------------------------------- |
//! | macOS, Linux  | `$XDG_CONFIG_HOME/termx`, or `~/.config/termx`     |
//! | Windows       | `%APPDATA%\termx`                                  |
//!
//! [`ENV_VAR`] (`TERMX_CONFIG_DIR`) names another folder. The folder holds
//! `config.toml` and the `themes` folder.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The environment variable that names the configuration folder.
pub const ENV_VAR: &str = "TERMX_CONFIG_DIR";
/// The name of the configuration file.
pub const FILE_NAME: &str = "config.toml";
/// The name of the folder of the themes.
pub const THEMES_DIR: &str = "themes";

const APP_DIR: &str = "termx";

/// The configuration folder and what is in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigPaths {
    dir: PathBuf,
}

impl ConfigPaths {
    /// The configuration in `dir`.
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// The configuration folder.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// `config.toml`.
    #[must_use]
    pub fn file(&self) -> PathBuf {
        self.dir.join(FILE_NAME)
    }

    /// The folder of the themes.
    #[must_use]
    pub fn themes_dir(&self) -> PathBuf {
        self.dir.join(THEMES_DIR)
    }

    /// The file of the theme `name`. `name` must be a valid theme name
    /// ([`super::theme::is_valid_theme_name`]).
    #[must_use]
    pub fn theme_file(&self, name: &str) -> PathBuf {
        self.themes_dir().join(format!("{name}.toml"))
    }
}

/// The configuration folder on the operating system `os` (a value of
/// [`std::env::consts::OS`]), or `None` when the base folder it needs is
/// unknown.
#[must_use]
pub fn config_dir_for(
    os: &str,
    home: Option<&Path>,
    app_data: Option<&Path>,
    xdg_config_home: Option<&Path>,
) -> Option<PathBuf> {
    if os == "windows" {
        return Some(app_data?.join(APP_DIR));
    }
    // The XDG specification says to ignore relative paths.
    let base = match xdg_config_home.filter(|path| path.is_absolute()) {
        Some(base) => base.to_owned(),
        None => home?.join(".config"),
    };
    Some(base.join(APP_DIR))
}

/// The configuration folder from the environment: [`ENV_VAR`] wins.
#[must_use]
pub fn config_dir_from_env(
    os: &str,
    variable: impl Fn(&str) -> Option<OsString>,
    home: Option<&Path>,
) -> Option<PathBuf> {
    let directory = |name: &str| {
        variable(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    if let Some(dir) = directory(ENV_VAR) {
        return Some(dir);
    }
    let app_data = directory("APPDATA").or_else(|| Some(home?.join("AppData").join("Roaming")));
    config_dir_for(
        os,
        home,
        app_data.as_deref(),
        directory("XDG_CONFIG_HOME").as_deref(),
    )
}

/// The configuration folder of this process.
#[must_use]
pub fn config_dir() -> Option<PathBuf> {
    config_dir_from_env(
        std::env::consts::OS,
        |name| std::env::var_os(name),
        std::env::home_dir().as_deref(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> PathBuf {
        Path::new("/home/ana").to_owned()
    }

    #[test]
    fn the_folder_is_the_one_of_each_platform() {
        assert_eq!(
            config_dir_for("macos", Some(&home()), None, None).unwrap(),
            home().join(".config").join("termx")
        );
        // Absolute on the platform the test runs on.
        let xdg = std::env::temp_dir().join("xdg");
        assert_eq!(
            config_dir_for("linux", Some(&home()), None, Some(&xdg)).unwrap(),
            xdg.join("termx")
        );
        assert_eq!(
            config_dir_for("linux", Some(&home()), None, Some(Path::new("relative"))).unwrap(),
            home().join(".config").join("termx")
        );
        assert_eq!(
            config_dir_for("windows", Some(&home()), Some(Path::new("/roaming")), None).unwrap(),
            Path::new("/roaming").join("termx")
        );
        assert_eq!(config_dir_for("linux", None, None, None), None);
    }

    #[test]
    fn the_environment_variable_wins() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |name: &str| {
                pairs
                    .iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| OsString::from(value))
            }
        };
        assert_eq!(
            config_dir_from_env("macos", env(&[(ENV_VAR, "/elsewhere")]), Some(&home())).unwrap(),
            Path::new("/elsewhere")
        );
        assert_eq!(
            config_dir_from_env("macos", env(&[(ENV_VAR, "")]), Some(&home())).unwrap(),
            home().join(".config").join("termx")
        );
        assert_eq!(
            config_dir_from_env("windows", env(&[]), Some(&home())).unwrap(),
            home().join("AppData").join("Roaming").join("termx")
        );
        let paths = ConfigPaths::new("/c");
        assert_eq!(paths.file(), Path::new("/c").join("config.toml"));
        assert_eq!(
            paths.theme_file("x"),
            Path::new("/c").join("themes").join("x.toml")
        );
    }
}
