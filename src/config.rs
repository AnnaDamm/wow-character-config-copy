use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Persistent settings, stored in the user's config dir (never inside the project folder).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// "World of Warcraft" installation folder (contains _retail_, _forever_, ...)
    pub install_dir: PathBuf,
    /// Game flavor folder, e.g. "_retail_"
    pub flavor: String,
    /// Account folder below WTF/Account, e.g. "MYACCOUNT"
    pub account: String,
    /// Main character (source) as "Realm/Folder", relative to the account folder
    pub source_char: Option<String>,
    /// UI language code ("en", "de", "fr"); None = follow the OS
    pub language: Option<String>,
}

pub fn config_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("wow-character-config-copy")
        .join("config.toml")
}

/// Renames an unreadable settings file to <name>.corrupt-<timestamp> so it is not lost
/// when the program saves new settings.
pub fn set_aside_corrupt(path: &std::path::Path) {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let _ = std::fs::rename(path, path.with_file_name(format!("{name}.corrupt-{stamp}")));
}

pub fn backup_root() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("wow-character-config-copy")
        .join("backups")
}

impl Config {
    /// Reads the config file without validating the paths.
    pub fn load_raw() -> Option<Config> {
        let path = config_path();
        let text = std::fs::read_to_string(&path).ok()?;
        match toml::from_str(&text) {
            Ok(c) => Some(c),
            Err(_) => {
                set_aside_corrupt(&path);
                None
            }
        }
    }

    /// Reads the config file; None if the configured account folder no longer exists.
    pub fn load() -> Option<Config> {
        Self::load_raw().filter(|c| c.account_dir().is_dir())
    }

    pub fn save(&self) -> Result<(), String> {
        let path = config_path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        crate::wow::write_atomic(&path, text.as_bytes()).map_err(|e| e.to_string())
    }

    pub fn flavor_dir(&self) -> PathBuf {
        if self.flavor.is_empty() { self.install_dir.clone() } else { self.install_dir.join(&self.flavor) }
    }

    pub fn account_dir(&self) -> PathBuf {
        self.flavor_dir().join("WTF").join("Account").join(&self.account)
    }
}
