use std::ops::{Deref, DerefMut};
use std::path::PathBuf;

use just_menu_core::config::{self as core_cfg, CoreConfig};
use serde::{Deserialize, Serialize};

pub const APP_DIR: &str = "just-wifi-menu";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    #[serde(flatten)]
    pub core: CoreConfig,
    pub min_signal_strength: u8,
    pub auto_scan_interval_secs: u64,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            core: CoreConfig::default(),
            min_signal_strength: 0,
            auto_scan_interval_secs: 15,
        }
    }
}

impl Deref for AppConfig {
    type Target = CoreConfig;
    fn deref(&self) -> &Self::Target {
        &self.core
    }
}

impl DerefMut for AppConfig {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.core
    }
}

impl AppConfig {
    /// Carrega a configuração em cascata (`just-menus/config.toml` -> `just-wifi-menu/config.toml`).
    pub fn load() -> Self {
        core_cfg::load_cascaded(APP_DIR)
    }

    /// Salva a configuração local em `~/.config/just-wifi-menu/config.toml`.
    pub fn save(&self) {
        core_cfg::save_local(APP_DIR, self);
    }

    /// Salva as preferências visuais/comportamento compartilhadas em `~/.config/just-menus/config.toml`.
    pub fn save_global(&self) {
        core_cfg::save_global_core(&self.core);
    }
}

pub fn paths() -> Option<(PathBuf, PathBuf, PathBuf)> {
    core_cfg::app_paths(APP_DIR)
}

pub fn apply_css(config: &AppConfig) {
    core_cfg::apply_css(APP_DIR, &config.core);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Language;

    #[test]
    fn partial_toml_uses_defaults_for_missing_fields() {
        let parsed: AppConfig = toml::from_str(
            r#"
            language = "en"
            window_width = 450
            close_on_connect = true
            anchor = "bottom-right"
            "#,
        )
        .expect("TOML parcial deve desserializar");

        assert_eq!(parsed.language, Language::En);
        assert_eq!(parsed.window_width, 450);
        assert_eq!(parsed.window_height, 500);
        assert!(parsed.close_on_connect);
        assert!(parsed.close_on_focus_loss);
        assert_eq!(parsed.anchor, "bottom-right");
        assert_eq!(parsed.margin_top, 10);
    }
}
