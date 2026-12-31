use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

use crate::theme::ThemeMode;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedPreset {
    pub name: String,
    pub query: String,
    pub exclude: String,
    pub use_regex: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub theme: String,
    pub text_scale: f32,
    pub row_density: String,
    pub particles_enabled: bool,
    pub show_context_lines: bool,
    pub max_buffer_lines: usize,
    pub custom_presets: Vec<SavedPreset>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme: "SakuraCyberpunk".to_string(),
            text_scale: 1.0,
            row_density: "Normal".to_string(),
            particles_enabled: true,
            show_context_lines: true,
            max_buffer_lines: 25_000,
            custom_presets: Vec::new(),
        }
    }
}

impl AppConfig {
    pub fn path() -> Option<PathBuf> {
        let base = std::env::var("XDG_CONFIG_HOME")
            .ok()
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var("HOME").ok().map(|h| PathBuf::from(h).join(".config")))?;
        Some(base.join("nekolog").join("config.json"))
    }

    pub fn load() -> Self {
        let Some(p) = Self::path() else {
            return Self::default();
        };
        let Ok(raw) = fs::read_to_string(p) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(p) = Self::path() else {
            return;
        };
        if let Some(parent) = p.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(p, json);
        }
    }

    pub fn theme_to_str(theme: ThemeMode) -> &'static str {
        match theme {
            ThemeMode::SakuraCyberpunk => "SakuraCyberpunk",
            ThemeMode::TokyoNeon => "TokyoNeon",
            ThemeMode::MatchaMaid => "MatchaMaid",
            ThemeMode::MidnightNeko => "MidnightNeko",
        }
    }

    pub fn str_to_theme(s: &str) -> ThemeMode {
        match s {
            "TokyoNeon" => ThemeMode::TokyoNeon,
            "MatchaMaid" => ThemeMode::MatchaMaid,
            "MidnightNeko" => ThemeMode::MidnightNeko,
            _ => ThemeMode::SakuraCyberpunk,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_roundtrip() {
        let cfg = AppConfig {
            theme: AppConfig::theme_to_str(ThemeMode::TokyoNeon).into(),
            text_scale: 1.2,
            row_density: "Compact".into(),
            particles_enabled: false,
            show_context_lines: false,
            max_buffer_lines: 50_000,
            custom_presets: vec![SavedPreset {
                name: "My Auth".into(),
                query: "sudo".into(),
                exclude: "cron".into(),
                use_regex: false,
            }],
        };
        let json = serde_json::to_string(&cfg).unwrap();
        let decoded: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(AppConfig::str_to_theme(&decoded.theme), ThemeMode::TokyoNeon);
        assert_eq!(decoded.row_density, "Compact");
        assert_eq!(decoded.custom_presets.len(), 1);
    }
}
