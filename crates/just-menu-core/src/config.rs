use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};

use gtk::gdk;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::i18n::{Language, ThemePreset};

pub const DEFAULT_CSS: &str = include_str!("default_style.css");
pub const GLOBAL_DIR_NAME: &str = "just-menus";

/// Configurações visuais e de comportamento compartilhadas entre todos os menus do ecossistema.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CoreConfig {
    pub language: Language,
    pub editor: String,
    pub window_width: i32,
    pub window_height: i32,
    pub close_on_connect: bool,
    pub close_on_focus_loss: bool,
    pub anchor: String,
    pub margin_top: i32,
    pub margin_right: i32,
    pub margin_bottom: i32,
    pub margin_left: i32,
    pub primary_color: String,
    pub secondary_color: String,
    pub bg_color: String,
    pub text_color: String,
    pub border_radius: i32,
    pub spacing: i32,
    pub row_padding: i32,
}

impl Default for CoreConfig {
    fn default() -> Self {
        Self {
            language: Language::Pt,
            editor: String::new(),
            window_width: 400,
            window_height: 500,
            close_on_connect: false,
            close_on_focus_loss: true,
            anchor: "top-right".to_string(),
            margin_top: 10,
            margin_right: 10,
            margin_bottom: 8,
            margin_left: 8,
            primary_color: "#89b4fa".to_string(),
            secondary_color: "#313244".to_string(),
            bg_color: "#181825".to_string(),
            text_color: "#cdd6f4".to_string(),
            border_radius: 10,
            spacing: 10,
            row_padding: 6,
        }
    }
}

impl CoreConfig {
    pub fn apply_preset(&mut self, preset: ThemePreset) {
        let (primary, secondary, bg, text) = preset.colors();
        self.primary_color = primary.to_string();
        self.secondary_color = secondary.to_string();
        self.bg_color = bg.to_string();
        self.text_color = text.to_string();
    }
}

/// Carrega uma configuração mesclando:
/// 1) `T::default()`
/// 2) `~/.config/just-menus/config.toml` (se existir)
/// 3) `~/.config/<app_dir>/config.toml` (criando os arquivos padrão caso não existam)
pub fn load_cascaded<T>(app_dir: &str) -> T
where
    T: Default + Serialize + DeserializeOwned,
{
    ensure_app_files::<T>(app_dir);

    let mut base = toml::Value::try_from(T::default())
        .ok()
        .and_then(|v| v.as_table().cloned())
        .unwrap_or_default();

    if let Some((_, global_cfg, _)) = app_paths(GLOBAL_DIR_NAME)
        && let Ok(content) = fs::read_to_string(&global_cfg)
        && let Ok(table) = toml::from_str::<toml::Table>(&content)
    {
        merge_tables(&mut base, table);
    }

    if let Some((_, local_cfg, _)) = app_paths(app_dir)
        && let Ok(content) = fs::read_to_string(&local_cfg)
        && let Ok(table) = toml::from_str::<toml::Table>(&content)
    {
        merge_tables(&mut base, table);
    }

    toml::Value::Table(base).try_into().unwrap_or_default()
}

/// Salva a configuração local de um menu em `~/.config/<app_dir>/config.toml`.
pub fn save_local<T: Serialize>(app_dir: &str, cfg: &T) {
    let Some((dir, config_path, _)) = app_paths(app_dir) else {
        return;
    };
    write_toml_file(&dir, &config_path, cfg);
}

/// Salva as configurações compartilhadas no arquivo global `~/.config/just-menus/config.toml`.
pub fn save_global_core(core: &CoreConfig) {
    let Some((dir, config_path, _)) = app_paths(GLOBAL_DIR_NAME) else {
        return;
    };
    write_toml_file(&dir, &config_path, core);
}

/// Retorna `(diretorio, config.toml, style.css)` para o diretório informado.
pub fn app_paths(app_dir: &str) -> Option<(PathBuf, PathBuf, PathBuf)> {
    let dir = config_root()?.join(app_dir);
    let config_path = dir.join("config.toml");
    let style_path = dir.join("style.css");
    Some((dir, config_path, style_path))
}

fn ensure_app_files<T: Default + Serialize>(app_dir: &str) {
    let Some((dir, config_path, style_path)) = app_paths(app_dir) else {
        return;
    };
    if let Err(e) = fs::create_dir_all(&dir) {
        tracing::warn!("Não foi possível criar {}: {e}", dir.display());
        return;
    }
    if !config_path.exists()
        && let Ok(serialized) = toml::to_string_pretty(&T::default())
    {
        let _ = fs::write(&config_path, serialized);
    }
    if !style_path.exists() {
        let _ = fs::write(&style_path, DEFAULT_CSS);
    }
}

fn write_toml_file<T: Serialize>(dir: &Path, path: &Path, value: &T) {
    if let Err(e) = fs::create_dir_all(dir) {
        tracing::warn!("Não foi possível criar {}: {e}", dir.display());
        return;
    }
    match toml::to_string_pretty(value) {
        Ok(serialized) => {
            if let Err(e) = fs::write(path, serialized) {
                tracing::warn!("Erro ao salvar {}: {e}", path.display());
            }
        }
        Err(e) => tracing::warn!("Erro ao serializar config: {e}"),
    }
}

fn merge_tables(base: &mut toml::Table, overlay: toml::Table) {
    for (k, v) in overlay {
        match (base.get_mut(&k), v) {
            (Some(toml::Value::Table(base_sub)), toml::Value::Table(overlay_sub)) => {
                merge_tables(base_sub, overlay_sub);
            }
            (_, val) => {
                base.insert(k, val);
            }
        }
    }
}

thread_local! {
    static BASE_PROVIDER: RefCell<Option<gtk::CssProvider>> = const { RefCell::new(None) };
    static GLOBAL_PROVIDER: RefCell<Option<gtk::CssProvider>> = const { RefCell::new(None) };
    static USER_PROVIDER: RefCell<Option<gtk::CssProvider>> = const { RefCell::new(None) };
    static DYNAMIC_PROVIDER: RefCell<Option<gtk::CssProvider>> = const { RefCell::new(None) };
}

/// Aplica CSS em cascata:
/// 1) `DEFAULT_CSS` embutido
/// 2) `~/.config/just-menus/style.css` (global)
/// 3) `~/.config/<app_dir>/style.css` (exclusivo do menu)
/// 4) Overrides dinâmicos do `CoreConfig`
pub fn apply_css(app_dir: &str, core: &CoreConfig) {
    let Some(display) = gdk::Display::default() else {
        return;
    };

    BASE_PROVIDER.with(|slot| {
        if slot.borrow().is_none() {
            let provider = gtk::CssProvider::new();
            provider.load_from_string(DEFAULT_CSS);
            gtk::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
            *slot.borrow_mut() = Some(provider);
        }
    });

    reload_path_provider(
        &display,
        &GLOBAL_PROVIDER,
        app_paths(GLOBAL_DIR_NAME).map(|(_, _, s)| s),
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 25,
    );

    reload_path_provider(
        &display,
        &USER_PROVIDER,
        app_paths(app_dir).map(|(_, _, s)| s),
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 50,
    );

    DYNAMIC_PROVIDER.with(|slot| {
        if let Some(old) = slot.borrow_mut().take() {
            gtk::style_context_remove_provider_for_display(&display, &old);
        }
        let dyn_provider = gtk::CssProvider::new();
        dyn_provider.load_from_string(&build_dynamic_css(core));
        gtk::style_context_add_provider_for_display(
            &display,
            &dyn_provider,
            gtk::STYLE_PROVIDER_PRIORITY_USER,
        );
        *slot.borrow_mut() = Some(dyn_provider);
    });
}

fn reload_path_provider(
    display: &gdk::Display,
    slot: &'static std::thread::LocalKey<RefCell<Option<gtk::CssProvider>>>,
    path: Option<PathBuf>,
    priority: u32,
) {
    slot.with(|cell| {
        if let Some(old) = cell.borrow_mut().take() {
            gtk::style_context_remove_provider_for_display(display, &old);
        }
        if let Some(p) = path
            && p.exists()
        {
            let provider = gtk::CssProvider::new();
            provider.load_from_path(&p);
            gtk::style_context_add_provider_for_display(display, &provider, priority);
            *cell.borrow_mut() = Some(provider);
        }
    });
}

fn build_dynamic_css(config: &CoreConfig) -> String {
    let radius = config.border_radius.clamp(0, 32);
    let shell_radius = (radius + 4).clamp(4, 36);
    let pad = config.row_padding.clamp(0, 24);
    let gap = config.spacing.clamp(2, 24);
    let primary = sanitize_color(&config.primary_color, "#89b4fa");
    let secondary = sanitize_color(&config.secondary_color, "#313244");
    let bg = sanitize_color(&config.bg_color, "#181825");
    let text = sanitize_color(&config.text_color, "#cdd6f4");

    format!(
        r#"
@define-color menu_bg alpha({bg}, 0.96);
@define-color menu_surface alpha({secondary}, 0.78);
@define-color menu_surface_hover alpha({secondary}, 0.98);
@define-color menu_connected alpha({primary}, 0.18);
@define-color menu_border alpha({primary}, 0.42);
@define-color menu_accent {primary};
@define-color menu_text {text};

.just-menu-shell,
.wifi-menu-shell,
.bt-menu-shell {{
    border-radius: {shell_radius}px;
}}

.just-list > row,
.wifi-list > row,
.bt-list > row {{
    margin-bottom: {gap}px;
}}

.just-row,
.just-about-card,
.just-inline-box,
.wifi-row,
.wifi-about-card,
.wifi-password-box,
.bt-row,
.bt-about-card,
.bt-pairing-box {{
    border-radius: {radius}px;
}}

.just-row,
.wifi-row,
.bt-row {{
    padding: 0;
}}

.just-row-expand-btn,
.wifi-row-expand-btn,
.bt-row-expand-btn {{
    padding: {pad}px 10px;
}}

.just-icon-btn,
.just-action-btn,
.just-connect-btn,
.just-forget-btn,
.wifi-icon-btn,
.wifi-action-btn,
.wifi-scan-btn,
.wifi-connect-btn,
.wifi-forget-btn,
.bt-icon-btn,
.bt-action-btn,
.bt-scan-btn,
.bt-connect-btn,
.bt-forget-btn {{
    border-radius: {radius}px;
}}
"#
    )
}

/// Valida cores hexadecimais `#RGB`, `#RRGGBB` ou `#RRGGBBAA`.
pub fn sanitize_color<'a>(value: &'a str, fallback: &'a str) -> &'a str {
    let trimmed = value.trim();
    if trimmed.starts_with('#')
        && matches!(trimmed.len(), 4 | 7 | 9)
        && trimmed[1..].chars().all(|c| c.is_ascii_hexdigit())
    {
        trimmed
    } else {
        fallback
    }
}

fn config_root() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return Some(PathBuf::from(xdg));
    }

    std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_color_rejects_non_hex_injection() {
        assert_eq!(sanitize_color("#89b4fa", "#000000"), "#89b4fa");
        assert_eq!(sanitize_color("#fff", "#000000"), "#fff");
        assert_eq!(sanitize_color("#zzzzzz", "#000000"), "#000000");
        assert_eq!(sanitize_color("#12;bad", "#000000"), "#000000");
    }

    #[test]
    fn merge_tables_overrides_only_specified_keys() {
        let mut base: toml::Table = toml::from_str(
            r##"
            language = "pt"
            primary_color = "#89b4fa"
            margin_top = 10
            "##,
        )
        .unwrap();
        let overlay: toml::Table = toml::from_str(
            r##"
            primary_color = "#fabd2f"
            "##,
        )
        .unwrap();

        merge_tables(&mut base, overlay);

        assert_eq!(base.get("language").and_then(|v| v.as_str()), Some("pt"));
        assert_eq!(
            base.get("primary_color").and_then(|v| v.as_str()),
            Some("#fabd2f")
        );
        assert_eq!(base.get("margin_top").and_then(|v| v.as_integer()), Some(10));
    }
}
