use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Pt,
    En,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemePreset {
    Catppuccin,
    TokyoNight,
    Nord,
    Gruvbox,
}

impl ThemePreset {
    pub fn colors(self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            Self::Catppuccin => ("#89b4fa", "#313244", "#181825", "#cdd6f4"),
            Self::TokyoNight => ("#7aa2f7", "#24283b", "#1a1b26", "#c0caf5"),
            Self::Nord => ("#88c0d0", "#3b4252", "#2e3440", "#eceff4"),
            Self::Gruvbox => ("#fabd2f", "#3c3836", "#282828", "#ebdbb2"),
        }
    }
}
