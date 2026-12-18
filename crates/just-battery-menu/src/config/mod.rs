use std::ops::{Deref, DerefMut};
use std::path::PathBuf;

use just_menu_core::config::{self as core_cfg, CoreConfig};
use serde::{Deserialize, Serialize};

pub const APP_DIR: &str = "just-battery-menu";
pub const DEFAULT_CONSERVATION_PATH: &str =
    "/sys/bus/platform/drivers/ideapad_acpi/VPC2004:00/conservation_mode";
pub const DEFAULT_CONSERVATION_ON_CMD: &str = "sudo -n /usr/local/bin/battery_life.sh";
pub const DEFAULT_CONSERVATION_OFF_CMD: &str = "sudo -n /usr/local/bin/full_charge.sh";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    #[serde(flatten)]
    pub core: CoreConfig,
    /// Dispositivo em `/sys/class/backlight/` (vazio = detecção automática).
    pub backlight_device: String,
    /// Brilho mínimo permitido pelo slider (evita apagar a tela completamente).
    pub min_brightness_percent: u8,
    /// Caminho sysfs do modo de conservação de bateria (IdeaPad ACPI).
    pub conservation_path: String,
    /// Comando fallback para ativar modo de conservação quando o sysfs não tem permissão de escrita.
    pub conservation_on_cmd: String,
    /// Comando fallback para desativar modo de conservação quando o sysfs não tem permissão de escrita.
    pub conservation_off_cmd: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            core: CoreConfig::default(),
            backlight_device: String::new(),
            min_brightness_percent: 5,
            conservation_path: DEFAULT_CONSERVATION_PATH.to_string(),
            conservation_on_cmd: DEFAULT_CONSERVATION_ON_CMD.to_string(),
            conservation_off_cmd: DEFAULT_CONSERVATION_OFF_CMD.to_string(),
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
    /// Carrega a configuração em cascata (`just-menus/config.toml` -> `just-battery-menu/config.toml`).
    pub fn load() -> Self {
        let mut cfg: Self = core_cfg::load_cascaded(APP_DIR);
        cfg.min_brightness_percent = cfg.min_brightness_percent.clamp(0, 50);
        cfg
    }

    /// Salva a configuração local em `~/.config/just-battery-menu/config.toml`.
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
            min_brightness_percent = 10
            anchor = "bottom-right"
            "#,
        )
        .expect("TOML parcial deve desserializar");

        assert_eq!(parsed.language, Language::En);
        assert_eq!(parsed.min_brightness_percent, 10);
        assert_eq!(parsed.anchor, "bottom-right");
        assert!(parsed.backlight_device.is_empty());
        assert_eq!(parsed.conservation_path, DEFAULT_CONSERVATION_PATH);
        assert_eq!(parsed.margin_top, 10);
    }
}
