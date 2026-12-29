//! Loads and saves `%LOCALAPPDATA%\SakugaBar\config.toml` and `pins.toml`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "default_true")]
    pub vfx_enabled: bool,
    #[serde(default = "default_bar_height")]
    pub bar_height: i32,
    #[serde(default = "default_edge")]
    pub edge: String,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_opacity")]
    pub glass_opacity: u8,
    #[serde(default = "default_true")]
    pub auto_hide: bool,
    #[serde(default = "default_true")]
    pub show_cpu: bool,
    #[serde(default = "default_true")]
    pub show_ram: bool,
    #[serde(default = "default_true")]
    pub show_gpu: bool,
    #[serde(default = "default_true")]
    pub show_disk: bool,
    #[serde(default = "default_true")]
    pub show_temp: bool,
    #[serde(default = "default_true")]
    pub show_pill: bool,
    #[serde(default = "default_true")]
    pub show_battery: bool,
}

fn default_true() -> bool {
    true
}

fn default_bar_height() -> i32 {
    50
}

fn default_edge() -> String {
    "bottom".to_string()
}

fn default_theme() -> String {
    "dark".to_string()
}

fn default_opacity() -> u8 {
    14
}

impl Default for Config {
    fn default() -> Self {
        Self {
            vfx_enabled: true,
            bar_height: default_bar_height(),
            edge: default_edge(),
            theme: default_theme(),
            glass_opacity: default_opacity(),
            auto_hide: true,
            show_cpu: true,
            show_ram: true,
            show_gpu: true,
            show_disk: true,
            show_temp: true,
            show_pill: true,
            show_battery: true,
        }
    }
}

impl Config {
    pub fn path() -> Option<PathBuf> {
        std::env::var_os("LOCALAPPDATA")
            .map(|p| PathBuf::from(p).join("SakugaBar").join("config.toml"))
    }

    pub fn load_or_default() -> Self {
        let Some(path) = Self::path() else {
            return Self::default();
        };
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(mut cfg) = toml::from_str::<Config>(&text) {
                cfg.glass_opacity = cfg.glass_opacity.clamp(5, 85);
                return cfg;
            }
        } else {
            let cfg = Self::default();
            cfg.save();
            return cfg;
        }
        Self::default()
    }

    pub fn save(&self) {
        let Some(path) = Self::path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(s) = toml::to_string_pretty(self) {
            let _ = std::fs::write(&path, s);
        }
    }

    pub fn is_dark(&self) -> bool {
        !self.theme.eq_ignore_ascii_case("light")
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PinOverrides {
    #[serde(default)]
    pub added: Vec<String>,
    #[serde(default)]
    pub removed: Vec<String>,
}

impl PinOverrides {
    fn path() -> Option<PathBuf> {
        std::env::var_os("LOCALAPPDATA")
            .map(|p| PathBuf::from(p).join("SakugaBar").join("pins.toml"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::path() else {
            return Self::default();
        };
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| toml::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = Self::path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(s) = toml::to_string_pretty(self) {
            let _ = std::fs::write(&path, s);
        }
    }
}
