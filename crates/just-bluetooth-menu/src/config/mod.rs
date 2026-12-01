use std::ops::{Deref, DerefMut};
use std::path::PathBuf;

use just_menu_core::config::{self as core_cfg, CoreConfig};
use serde::{Deserialize, Serialize};

pub const APP_DIR: &str = "just-bluetooth-menu";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscoverableMode {
    #[default]
    WhileOpen,
    Always,
    Hidden,
    Temporary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    #[serde(flatten)]
    pub core: CoreConfig,
    pub preferred_adapter: String,
    pub discoverable_mode: DiscoverableMode,
    pub discoverable_timeout_secs: u32,
    pub auto_trust_on_pair: bool,
    pub show_unnamed_devices: bool,
    pub auto_scan_on_open: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            core: CoreConfig::default(),
            preferred_adapter: String::new(),
            discoverable_mode: DiscoverableMode::WhileOpen,
            discoverable_timeout_secs: 120,
            auto_trust_on_pair: true,
            show_unnamed_devices: false,
            auto_scan_on_open: true,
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
    /// Carrega a configuração em cascata (`just-menus/config.toml` -> `just-bluetooth-menu/config.toml`).
    pub fn load() -> Self {
        let mut cfg: Self = core_cfg::load_cascaded(APP_DIR);
        // Garante defaults específicos de Bluetooth quando não definidos no TOML.
        if cfg.discoverable_timeout_secs == 0 {
            cfg.discoverable_timeout_secs = 120;
        }
        cfg
    }

    /// Salva a configuração local em `~/.config/just-bluetooth-menu/config.toml`.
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
            discoverable_mode = "temporary"
            anchor = "bottom-right"
            "#,
        )
        .expect("TOML parcial deve desserializar");

        assert_eq!(parsed.language, Language::En);
        assert_eq!(parsed.window_width, 450);
        assert_eq!(parsed.window_height, 500);
        assert!(parsed.close_on_connect);
        assert!(parsed.close_on_focus_loss);
        assert_eq!(parsed.discoverable_mode, DiscoverableMode::Temporary);
        assert!(parsed.auto_trust_on_pair);
        assert_eq!(parsed.anchor, "bottom-right");
        assert_eq!(parsed.margin_top, 10);
    }
}
