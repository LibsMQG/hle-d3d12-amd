//! Names of earlier releases, still read so that existing setups keep working.
//!
//! Before 2026-12-02 this project's settings, config file and default folder
//! had another prefix (`OLD_ENV`, `OLD_CONFIG`, `OLD_DIR`). Nothing here is
//! needed by a new setup; it only carries an old one over:
//!
//! * [`adopt_old_env`]: each `<OLD_ENV><NAME>` setting becomes `HLE_<NAME>`
//!   unless that is set already (setting names inside its value too, as
//!   `HLE_AB` lists them).
//! * [`config_file`]: `hle.toml`, or the old config file when only that exists.
//! * [`data_root`]: `<base>/hle`, or the old folder when only that exists
//!   (caches and saves stay where they are).

use std::path::{Path, PathBuf};

const OLD_ENV: &str = "VICTORY_";
const NEW_ENV: &str = "HLE_";
const OLD_CONFIG: &str = "victory.toml";
const NEW_CONFIG: &str = "hle.toml";
const OLD_DIR: &str = "victory";
const NEW_DIR: &str = "hle";

/// The settings to adopt: `(new name, value)` for every old-prefix variable
/// whose new name is not set.
fn adopted(vars: impl Iterator<Item = (String, String)>, is_set: impl Fn(&str) -> bool) -> Vec<(String, String)> {
    vars.filter_map(|(name, value)| {
        let rest = name.strip_prefix(OLD_ENV)?;
        let new = format!("{NEW_ENV}{rest}");
        (!is_set(&new)).then(|| (new, value.replace(OLD_ENV, NEW_ENV)))
    })
    .collect()
}

/// Sets `HLE_<NAME>` from every old-prefix `<NAME>` that has no new one.
/// Call first thing in `main`, before any other thread starts.
pub fn adopt_old_env() {
    let vars = std::env::vars_os().filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)));
    for (name, value) in adopted(vars, |k| std::env::var_os(k).is_some()) {
        // SAFETY: called at the start of `main`, while the process has one thread.
        unsafe { std::env::set_var(name, value) };
    }
}

/// The config file to read when none is named: `hle.toml`, or the old one
/// when only that exists in the current folder.
pub fn config_file() -> PathBuf {
    pick(Path::new(NEW_CONFIG), Path::new(OLD_CONFIG))
}

/// `<base>/hle`, or `<base>/<old folder>` when only that exists.
pub fn data_root(base: &Path) -> PathBuf {
    pick(&base.join(NEW_DIR), &base.join(OLD_DIR))
}

fn pick(new: &Path, old: &Path) -> PathBuf {
    if !new.exists() && old.exists() { old } else { new }.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_settings_are_adopted_unless_the_new_one_is_set() {
        let vars = [
            ("VICTORY_FULLSCREEN".to_owned(), "0".to_owned()),
            ("VICTORY_AB".to_owned(), "20,VICTORY_SKIP_WC_BACK".to_owned()),
            ("VICTORY_FPS".to_owned(), "30".to_owned()),
            ("PATH".to_owned(), "x".to_owned()),
        ];
        let got = adopted(vars.into_iter(), |k| k == "HLE_FPS");
        assert_eq!(
            got,
            [
                ("HLE_FULLSCREEN".to_owned(), "0".to_owned()),
                ("HLE_AB".to_owned(), "20,HLE_SKIP_WC_BACK".to_owned()),
            ]
        );
    }

    #[test]
    fn the_old_folder_is_used_only_when_the_new_one_is_missing() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(data_root(tmp.path()), tmp.path().join("hle"));
        std::fs::create_dir(tmp.path().join("victory")).unwrap();
        assert_eq!(data_root(tmp.path()), tmp.path().join("victory"));
        std::fs::create_dir(tmp.path().join("hle")).unwrap();
        assert_eq!(data_root(tmp.path()), tmp.path().join("hle"));
    }
}
