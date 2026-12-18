//! The config contract: what every `ConfigBackend` must do with the files it stores.

use crate::{ConfigBackend, TomlFile};

/// A check of the config contract, run on a backend with nothing stored in it yet.
pub type Check = fn(&dyn ConfigBackend);

/// Writes the module `$module` with a test for each check of the config contract. `$set_up` is
/// given the check, makes a backend with nothing stored in it, and calls it with that. For
/// `ConfigFolder` that's a folder that doesn't exist yet. The checks write `settings.toml`,
/// `trusted.toml`, a theme and a project file.
#[macro_export]
macro_rules! config_contract {
    ($module:ident, $set_up:expr) => {
        $crate::config_contract!(@checks contract_tests($module, $set_up, config));
    };
    (@checks $then:ident($($with:tt)*)) => {
        $crate::$then! { $($with)*;
            self::{
                nothing_stored_reads_as_empty,
                written_settings_read_back,
                written_trust_reads_back,
                opening_settings_never_changes_them,
                a_written_theme_reads_back_and_is_never_replaced,
                a_project_file_is_replaced_by_each_write,
            },
        }
    };
}

#[doc(hidden)]
pub const CHECKS: &[(&str, Check)] = crate::config_contract!(@checks contract_table());

fn nothing_stored_reads_as_empty(backend: &dyn ConfigBackend) {
    assert_eq!(backend.read_settings().unwrap(), "");
    assert_eq!(backend.read_trusted().unwrap(), "");
    assert_eq!(backend.read_themes().unwrap(), []);
}

/// Each write replaces the whole file, down to nothing, and keeps its line endings as written.
fn written_settings_read_back(backend: &dyn ConfigBackend) {
    for text in [
        "density = \"dense\"\ntheme = \"nord\"\n",
        "theme = \"nord\"\n",
        "density = \"dense\"\r\ntheme = \"nord\"\r\n",
        "theme = \"nord\"",
        "",
    ] {
        backend.write_settings(text).unwrap();
        assert_eq!(backend.read_settings().unwrap(), text, "{text:?}");
    }
}

/// Each write replaces the whole file, and leaves the settings alone.
fn written_trust_reads_back(backend: &dyn ConfigBackend) {
    backend.write_settings("theme = \"nord\"\n").unwrap();
    for text in ["repositories = [\"/code/a\"]\n", ""] {
        backend.write_trusted(text).unwrap();
        assert_eq!(backend.read_trusted().unwrap(), text, "{text:?}");
    }
    assert_eq!(backend.read_settings().unwrap(), "theme = \"nord\"\n");
}

/// Asking where the file is, to open it, keeps what it holds.
fn opening_settings_never_changes_them(backend: &dyn ConfigBackend) {
    let text = "theme = \"nord\"\n";
    backend.write_settings(text).unwrap();
    backend.settings_file().unwrap();
    assert_eq!(backend.read_settings().unwrap(), text);
}

fn a_written_theme_reads_back_and_is_never_replaced(backend: &dyn ConfigBackend) {
    let theme = TomlFile::new("nord-copy", "extends = \"nord\"\n");
    backend.write_theme(&theme.name, &theme.text).unwrap();
    assert_eq!(backend.read_themes().unwrap(), std::slice::from_ref(&theme));
    assert!(backend.write_theme(&theme.name, "").is_err());
    assert_eq!(backend.read_themes().unwrap(), [theme]);
}

fn a_project_file_is_replaced_by_each_write(backend: &dyn ConfigBackend) {
    assert_eq!(backend.read_projects().unwrap(), []);
    for text in ["theme = \"tarkka-paper\"\n", "density = \"dense\"\n"] {
        backend.write_project("tarkka", text).unwrap();
        let project = TomlFile::new("tarkka", text);
        assert_eq!(backend.read_projects().unwrap(), [project]);
    }
}
