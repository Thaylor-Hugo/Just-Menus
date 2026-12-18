pub use just_menu_core::i18n::Language;

pub fn title(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Bateria & Brilho",
        Language::En => "Battery & Brightness",
    }
}

pub fn refresh_tooltip(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Atualizar informações",
        Language::En => "Refresh status",
    }
}

pub fn menu_tooltip(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Opções",
        Language::En => "Options",
    }
}

pub fn language_tooltip(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Alternar idioma (PT/EN)",
        Language::En => "Switch language (PT/EN)",
    }
}

pub fn menu_settings(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Personalização",
        Language::En => "Customization",
    }
}

pub fn menu_about(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Sobre",
        Language::En => "About",
    }
}

pub fn menu_open_config(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Abrir config.toml",
        Language::En => "Open config.toml",
    }
}

pub fn menu_open_style(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Abrir style.css",
        Language::En => "Open style.css",
    }
}

pub fn menu_close(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Fechar",
        Language::En => "Close",
    }
}

pub fn battery_section(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Bateria",
        Language::En => "Battery",
    }
}

pub fn battery_unavailable(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Bateria não detectada",
        Language::En => "Battery not detected",
    }
}

pub fn battery_state_charging(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Carregando",
        Language::En => "Charging",
    }
}

pub fn battery_state_discharging(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Descarregando",
        Language::En => "Discharging",
    }
}

pub fn battery_state_empty(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Vazia",
        Language::En => "Empty",
    }
}

pub fn battery_state_full(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Completa",
        Language::En => "Fully charged",
    }
}

pub fn battery_state_pending_charge(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Aguardando carga",
        Language::En => "Pending charge",
    }
}

pub fn battery_state_pending_discharge(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Na tomada",
        Language::En => "Pending discharge",
    }
}

pub fn battery_state_unknown(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Desconhecido",
        Language::En => "Unknown",
    }
}

pub fn time_to_full(lang: Language, formatted: &str) -> String {
    match lang {
        Language::Pt => format!("{formatted} até carga completa"),
        Language::En => format!("{formatted} until full"),
    }
}

pub fn time_to_empty(lang: Language, formatted: &str) -> String {
    match lang {
        Language::Pt => format!("{formatted} restantes"),
        Language::En => format!("{formatted} remaining"),
    }
}

pub fn brightness_section(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Brilho da Tela",
        Language::En => "Screen Brightness",
    }
}

pub fn brightness_unavailable(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Controle de brilho não disponível",
        Language::En => "Brightness control unavailable",
    }
}

pub fn profile_section(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Perfil de Energia",
        Language::En => "Power Profile",
    }
}

pub fn profile_unavailable(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "power-profiles-daemon indisponível",
        Language::En => "power-profiles-daemon unavailable",
    }
}

pub fn profile_label(lang: Language, profile: &str) -> &'static str {
    match (lang, profile) {
        (Language::Pt, "power-saver") => "Economia",
        (Language::En, "power-saver") => "Saver",
        (Language::Pt, "balanced") => "Equilibrado",
        (Language::En, "balanced") => "Balanced",
        (Language::Pt, "performance") => "Desempenho",
        (Language::En, "performance") => "Performance",
        (_, other) => other_profile_fallback(other),
    }
}

fn other_profile_fallback(profile: &str) -> &'static str {
    match profile {
        "power-saver" => "Power Saver",
        "balanced" => "Balanced",
        "performance" => "Performance",
        _ => "Custom",
    }
}

pub fn conservation_title(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Modo Conservação",
        Language::En => "Conservation Mode",
    }
}

pub fn conservation_subtitle(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Limita a carga para preservar a bateria",
        Language::En => "Limits charge to preserve battery health",
    }
}

pub fn conservation_enabled_msg(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Modo conservação ativado",
        Language::En => "Conservation mode enabled",
    }
}

pub fn conservation_disabled_msg(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Modo conservação desativado",
        Language::En => "Conservation mode disabled",
    }
}

pub fn profile_changed_msg(lang: Language, profile: &str) -> String {
    let label = profile_label(lang, profile);
    match lang {
        Language::Pt => format!("Perfil alterado para {label}"),
        Language::En => format!("Profile switched to {label}"),
    }
}

pub fn back(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Voltar",
        Language::En => "Back",
    }
}

pub fn settings_title(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Personalização",
        Language::En => "Customization",
    }
}

pub fn settings_appearance_section(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Aparência",
        Language::En => "Appearance",
    }
}

pub fn settings_position_section(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Janela e posição",
        Language::En => "Window & position",
    }
}

pub fn settings_behavior_section(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Comportamento",
        Language::En => "Behavior",
    }
}

pub fn settings_files_section(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Arquivos",
        Language::En => "Files",
    }
}

pub fn settings_reload_css(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Recarregar CSS",
        Language::En => "Reload CSS",
    }
}

pub fn settings_css_reloaded(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "CSS recarregado",
        Language::En => "CSS reloaded",
    }
}

pub fn settings_presets(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Tema rápido",
        Language::En => "Theme preset",
    }
}

pub fn settings_position(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Posição da janela",
        Language::En => "Window anchor",
    }
}

pub fn settings_margins(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Margens (T / D / B / E)",
        Language::En => "Margins (T / R / B / L)",
    }
}

pub fn settings_colors(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Cores (primária / superfície)",
        Language::En => "Colors (primary / surface)",
    }
}

pub fn settings_layout(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Raio / Espaço / Padding",
        Language::En => "Radius / Gap / Padding",
    }
}

pub fn settings_min_brightness(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Brilho mínimo do slider (%)",
        Language::En => "Minimum slider brightness (%)",
    }
}

pub fn settings_close_on_focus(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Fechar ao perder foco",
        Language::En => "Close on focus loss",
    }
}

pub fn settings_apply_global(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Aplicar estilo/layout a todos os menus (just-menus)",
        Language::En => "Apply style/layout to all menus (just-menus)",
    }
}

pub fn settings_saved_local(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Salvo em ~/.config/just-battery-menu/config.toml",
        Language::En => "Saved to ~/.config/just-battery-menu/config.toml",
    }
}

pub fn settings_saved_global(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Estilo/layout salvo em ~/.config/just-menus/config.toml",
        Language::En => "Style/layout saved to ~/.config/just-menus/config.toml",
    }
}

pub fn about_title(lang: Language) -> &'static str {
    match lang {
        Language::Pt => "Sobre",
        Language::En => "About",
    }
}

pub fn about_description(lang: Language) -> &'static str {
    match lang {
        Language::Pt => {
            "Menu leve de bateria, perfil de energia, modo conservação e brilho para Hyprland / Wayland."
        }
        Language::En => {
            "Lightweight battery, power profile, conservation mode, and brightness menu for Hyprland / Wayland."
        }
    }
}
