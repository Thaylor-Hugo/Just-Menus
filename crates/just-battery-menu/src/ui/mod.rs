use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc as std_mpsc;
use std::thread;
use std::time::Duration;

use futures::StreamExt;
use just_menu_core::i18n::ThemePreset;
use just_menu_core::layer_shell::{apply_layer_anchor, configure_layer_shell, setup_close_handlers};
use just_menu_core::widgets::{
    disable_scroll_until_focused, open_file_safe, open_uri_safe, rgba_to_hex,
};
use relm4::gtk;
use relm4::gtk::gdk;
use relm4::gtk::prelude::*;
use relm4::prelude::*;
use tokio::sync::mpsc;
use zbus::MatchRule;

use crate::backend::backlight;
use crate::backend::battery::{self, BatteryState};
use crate::backend::conservation;
use crate::backend::power;
use crate::backend::{self, SystemSnapshot};
use crate::config::{self, AppConfig};
use crate::i18n::{self, Language};

const REPO_URL: &str = env!("CARGO_PKG_REPOSITORY");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivePage {
    Main,
    Settings,
    About,
}

impl ActivePage {
    fn stack_name(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::Settings => "settings",
            Self::About => "about",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorTarget {
    Primary,
    Secondary,
}

#[derive(Debug)]
enum BackendCmd {
    Refresh,
    SetBrightnessPercent(u8),
    SetPowerProfile(String),
    SetConservation(bool),
    Shutdown(std_mpsc::SyncSender<()>),
}

#[allow(deprecated)]
pub struct BatteryApp {
    config: AppConfig,
    cmd_tx: mpsc::UnboundedSender<BackendCmd>,
    active_page: ActivePage,
    snapshot: SystemSnapshot,
    syncing_ui: Rc<Cell<bool>>,
    status_message: Option<String>,
    settings_feedback: Option<String>,
    primary_color_buffer: gtk::EntryBuffer,
    secondary_color_buffer: gtk::EntryBuffer,
    active_color_target: Option<ColorTarget>,
    color_chooser: gtk::ColorChooserWidget,
    close_on_focus_loss_flag: Rc<Cell<bool>>,
    window: Option<gtk::Window>,
    menu_popover: Option<gtk::Popover>,
    brightness_scale: Option<gtk::Scale>,
    conservation_switch: Option<gtk::Switch>,
}

#[derive(Debug)]
pub enum AppMsg {
    Snapshot(SystemSnapshot),
    ActionResult(Result<String, String>),
    BrightnessUpdated(Result<backlight::BrightnessInfo, String>),
    Refresh,
    BrightnessChanged(u8),
    SetPowerProfile(&'static str),
    ToggleConservation(bool),
    OpenSettings,
    OpenAbout,
    BackToMain,
    OpenConfigFile,
    OpenStyleFile,
    ReloadCss,
    ToggleLanguage,
    ApplyPreset(ThemePreset),
    SetAnchor(&'static str),
    SetMarginTop(i32),
    SetMarginRight(i32),
    SetMarginBottom(i32),
    SetMarginLeft(i32),
    SetBorderRadius(i32),
    SetSpacing(i32),
    SetRowPadding(i32),
    SetMinBrightness(u8),
    SetCloseOnFocusLoss(bool),
    PrimaryColorEdited,
    SecondaryColorEdited,
    ToggleColorPicker(ColorTarget),
    ColorPickerChanged(gdk::RGBA),
    ApplyGlobalStyle,
    CloseWindow,
    EscapePressed,
}

#[allow(deprecated)]
#[relm4::component(pub)]
impl SimpleComponent for BatteryApp {
    type Init = AppConfig;
    type Input = AppMsg;
    type Output = ();

    view! {
        #[name = "main_window"]
        gtk::Window {
            add_css_class: "just-menu-window",
            set_decorated: false,
            set_resizable: false,
            #[watch]
            set_default_size: (model.config.window_width, model.config.window_height),

            #[name = "shell"]
            gtk::Box {
                add_css_class: "just-menu-shell",
                set_orientation: gtk::Orientation::Vertical,

                #[name = "stack"]
                gtk::Stack {
                    set_transition_type: gtk::StackTransitionType::SlideLeftRight,
                    set_transition_duration: 180,
                    set_vhomogeneous: false,
                    #[watch]
                    set_visible_child_name: model.active_page.stack_name(),

                    // ==================== MAIN PAGE ====================
                    add_named[Some("main")] = &gtk::Box {
                        set_orientation: gtk::Orientation::Vertical,
                        set_margin_all: 14,
                        #[watch]
                        set_spacing: model.config.spacing,

                        // Header
                        gtk::Box {
                            set_orientation: gtk::Orientation::Horizontal,
                            set_spacing: 10,

                            gtk::Image {
                                set_icon_name: Some("battery-good-symbolic"),
                                set_pixel_size: 20,
                                add_css_class: "just-item-icon",
                            },

                            gtk::Box {
                                set_orientation: gtk::Orientation::Vertical,
                                set_hexpand: true,
                                set_valign: gtk::Align::Center,

                                gtk::Label {
                                    add_css_class: "just-title",
                                    set_halign: gtk::Align::Start,
                                    #[watch]
                                    set_label: i18n::title(model.config.language),
                                },

                                gtk::Label {
                                    add_css_class: "just-status",
                                    set_halign: gtk::Align::Start,
                                    #[watch]
                                    set_label: &model.header_subtitle(),
                                },
                            },

                            gtk::Button {
                                add_css_class: "just-icon-btn",
                                set_icon_name: "view-refresh-symbolic",
                                #[watch]
                                set_tooltip_text: Some(i18n::refresh_tooltip(model.config.language)),
                                connect_clicked => AppMsg::Refresh,
                            },

                            gtk::Button {
                                add_css_class: "just-icon-btn",
                                #[watch]
                                set_label: match model.config.language {
                                    Language::Pt => "PT",
                                    Language::En => "EN",
                                },
                                #[watch]
                                set_tooltip_text: Some(i18n::language_tooltip(model.config.language)),
                                set_valign: gtk::Align::Center,
                                connect_clicked => AppMsg::ToggleLanguage,
                            },

                            #[name = "menu_button"]
                            gtk::MenuButton {
                                add_css_class: "just-icon-btn",
                                set_icon_name: "view-more-symbolic",
                                #[watch]
                                set_tooltip_text: Some(i18n::menu_tooltip(model.config.language)),
                                #[wrap(Some)]
                                set_popover = &gtk::Popover {
                                    add_css_class: "just-menu-popover",
                                    #[name = "menu_popover_content"]
                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Vertical,
                                        set_spacing: 4,

                                        gtk::Button {
                                            add_css_class: "flat",
                                            add_css_class: "just-popover-btn",
                                            set_halign: gtk::Align::Fill,
                                            #[watch]
                                            set_label: i18n::menu_settings(model.config.language),
                                            connect_clicked => AppMsg::OpenSettings,
                                        },
                                        gtk::Button {
                                            add_css_class: "flat",
                                            add_css_class: "just-popover-btn",
                                            set_halign: gtk::Align::Fill,
                                            #[watch]
                                            set_label: i18n::menu_about(model.config.language),
                                            connect_clicked => AppMsg::OpenAbout,
                                        },
                                    }
                                }
                            },

                            gtk::Button {
                                add_css_class: "just-icon-btn",
                                set_icon_name: "window-close-symbolic",
                                #[watch]
                                set_tooltip_text: Some(i18n::menu_close(model.config.language)),
                                set_valign: gtk::Align::Center,
                                connect_clicked => AppMsg::CloseWindow,
                            },
                        },

                        // Battery Card
                        gtk::Box {
                            add_css_class: "just-row",
                            set_orientation: gtk::Orientation::Horizontal,
                            set_spacing: 12,
                            set_margin_top: 2,

                            gtk::Box {
                                set_orientation: gtk::Orientation::Horizontal,
                                set_spacing: 12,
                                set_margin_all: 12,
                                set_hexpand: true,

                                gtk::Image {
                                    #[watch]
                                    set_icon_name: Some(model.battery_icon_name()),
                                    set_pixel_size: 32,
                                    add_css_class: "just-item-icon",
                                },

                                gtk::Box {
                                    set_orientation: gtk::Orientation::Vertical,
                                    set_hexpand: true,
                                    set_spacing: 2,
                                    set_valign: gtk::Align::Center,

                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_spacing: 8,

                                        gtk::Label {
                                            add_css_class: "just-item-title",
                                            set_halign: gtk::Align::Start,
                                            #[watch]
                                            set_label: &model.battery_title(),
                                        },

                                        gtk::Label {
                                            add_css_class: "just-badge",
                                            #[watch]
                                            set_visible: model.snapshot.battery.is_some(),
                                            #[watch]
                                            set_label: model.battery_state_label(),
                                        },
                                    },

                                    gtk::Label {
                                        add_css_class: "just-subtitle",
                                        set_halign: gtk::Align::Start,
                                        #[watch]
                                        set_label: &model.battery_detail_label(),
                                    },
                                },
                            },
                        },

                        // Brightness Card
                        gtk::Box {
                            add_css_class: "just-row",
                            set_orientation: gtk::Orientation::Vertical,

                            gtk::Box {
                                set_orientation: gtk::Orientation::Vertical,
                                set_spacing: 8,
                                set_margin_all: 12,

                                gtk::Box {
                                    set_orientation: gtk::Orientation::Horizontal,
                                    set_spacing: 8,

                                    gtk::Image {
                                        set_icon_name: Some("display-brightness-symbolic"),
                                        set_pixel_size: 18,
                                        add_css_class: "just-item-icon",
                                    },

                                    gtk::Label {
                                        add_css_class: "just-item-title",
                                        set_halign: gtk::Align::Start,
                                        set_hexpand: true,
                                        #[watch]
                                        set_label: i18n::brightness_section(model.config.language),
                                    },

                                    gtk::Label {
                                        add_css_class: "just-badge",
                                        #[watch]
                                        set_label: &model.brightness_percent_label(),
                                    },
                                },

                                gtk::Label {
                                    add_css_class: "just-subtitle",
                                    set_halign: gtk::Align::Start,
                                    #[watch]
                                    set_visible: model.snapshot.brightness.is_none(),
                                    #[watch]
                                    set_label: i18n::brightness_unavailable(model.config.language),
                                },

                                #[name = "brightness_scale"]
                                gtk::Scale {
                                    set_orientation: gtk::Orientation::Horizontal,
                                    set_draw_value: false,
                                    set_hexpand: true,
                                    #[watch]
                                    set_sensitive: model.snapshot.brightness.is_some(),
                                    set_range: (model.config.min_brightness_percent as f64, 100.0),
                                    set_increments: (1.0, 5.0),
                                },

                                gtk::Box {
                                    set_orientation: gtk::Orientation::Horizontal,
                                    set_homogeneous: true,
                                    set_spacing: 6,
                                    #[watch]
                                    set_sensitive: model.snapshot.brightness.is_some(),

                                    gtk::Button {
                                        add_css_class: "just-action-btn",
                                        set_label: "25%",
                                        connect_clicked => AppMsg::BrightnessChanged(25),
                                    },
                                    gtk::Button {
                                        add_css_class: "just-action-btn",
                                        set_label: "50%",
                                        connect_clicked => AppMsg::BrightnessChanged(50),
                                    },
                                    gtk::Button {
                                        add_css_class: "just-action-btn",
                                        set_label: "75%",
                                        connect_clicked => AppMsg::BrightnessChanged(75),
                                    },
                                    gtk::Button {
                                        add_css_class: "just-action-btn",
                                        set_label: "100%",
                                        connect_clicked => AppMsg::BrightnessChanged(100),
                                    },
                                },
                            },
                        },

                        // Power Profile Card
                        gtk::Box {
                            add_css_class: "just-row",
                            set_orientation: gtk::Orientation::Vertical,

                            gtk::Box {
                                set_orientation: gtk::Orientation::Vertical,
                                set_spacing: 8,
                                set_margin_all: 12,

                                gtk::Box {
                                    set_orientation: gtk::Orientation::Horizontal,
                                    set_spacing: 8,

                                    gtk::Image {
                                        set_icon_name: Some("power-profile-balanced-symbolic"),
                                        set_pixel_size: 18,
                                        add_css_class: "just-item-icon",
                                    },

                                    gtk::Label {
                                        add_css_class: "just-item-title",
                                        set_halign: gtk::Align::Start,
                                        set_hexpand: true,
                                        #[watch]
                                        set_label: i18n::profile_section(model.config.language),
                                    },
                                },

                                gtk::Label {
                                    add_css_class: "just-subtitle",
                                    set_halign: gtk::Align::Start,
                                    #[watch]
                                    set_visible: model.snapshot.power.is_none(),
                                    #[watch]
                                    set_label: i18n::profile_unavailable(model.config.language),
                                },

                                gtk::Box {
                                    set_orientation: gtk::Orientation::Horizontal,
                                    set_homogeneous: true,
                                    set_spacing: 6,
                                    #[watch]
                                    set_visible: model.snapshot.power.is_some(),

                                    gtk::ToggleButton {
                                        add_css_class: "just-action-btn",
                                        #[watch]
                                        set_label: i18n::profile_label(model.config.language, "power-saver"),
                                        #[watch]
                                        set_active: model.is_profile_active("power-saver"),
                                        #[watch]
                                        set_sensitive: model.has_profile("power-saver"),
                                        connect_clicked => AppMsg::SetPowerProfile("power-saver"),
                                    },
                                    gtk::ToggleButton {
                                        add_css_class: "just-action-btn",
                                        #[watch]
                                        set_label: i18n::profile_label(model.config.language, "balanced"),
                                        #[watch]
                                        set_active: model.is_profile_active("balanced"),
                                        #[watch]
                                        set_sensitive: model.has_profile("balanced"),
                                        connect_clicked => AppMsg::SetPowerProfile("balanced"),
                                    },
                                    gtk::ToggleButton {
                                        add_css_class: "just-action-btn",
                                        #[watch]
                                        set_label: i18n::profile_label(model.config.language, "performance"),
                                        #[watch]
                                        set_active: model.is_profile_active("performance"),
                                        #[watch]
                                        set_sensitive: model.has_profile("performance"),
                                        connect_clicked => AppMsg::SetPowerProfile("performance"),
                                    },
                                },
                            },
                        },

                        // Conservation Mode Card (IdeaPad ACPI)
                        gtk::Box {
                            add_css_class: "just-row",
                            set_orientation: gtk::Orientation::Horizontal,
                            #[watch]
                            set_visible: model.snapshot.conservation.is_some(),

                            gtk::Box {
                                set_orientation: gtk::Orientation::Horizontal,
                                set_spacing: 10,
                                set_margin_all: 12,
                                set_hexpand: true,

                                gtk::Image {
                                    set_icon_name: Some("battery-level-60-symbolic"),
                                    set_pixel_size: 18,
                                    add_css_class: "just-item-icon",
                                },

                                gtk::Box {
                                    set_orientation: gtk::Orientation::Vertical,
                                    set_hexpand: true,
                                    set_spacing: 2,

                                    gtk::Label {
                                        add_css_class: "just-item-title",
                                        set_halign: gtk::Align::Start,
                                        #[watch]
                                        set_label: i18n::conservation_title(model.config.language),
                                    },

                                    gtk::Label {
                                        add_css_class: "just-subtitle",
                                        set_halign: gtk::Align::Start,
                                        #[watch]
                                        set_label: i18n::conservation_subtitle(model.config.language),
                                    },
                                },

                                #[name = "conservation_switch"]
                                gtk::Switch {
                                    set_valign: gtk::Align::Center,
                                },
                            },
                        },

                        // Status feedback label
                        gtk::Label {
                            add_css_class: "just-status",
                            set_halign: gtk::Align::Start,
                            set_wrap: true,
                            #[watch]
                            set_visible: model.status_message.is_some(),
                            #[watch]
                            set_label: model.status_message.as_deref().unwrap_or(""),
                        },
                    },

                    // ==================== SETTINGS PAGE ====================
                    add_named[Some("settings")] = &gtk::Box {
                        set_orientation: gtk::Orientation::Vertical,
                        set_margin_all: 14,
                        #[watch]
                        set_spacing: model.config.spacing,

                        gtk::Box {
                            set_orientation: gtk::Orientation::Horizontal,
                            set_spacing: 8,

                            gtk::Button {
                                add_css_class: "just-icon-btn",
                                set_icon_name: "go-previous-symbolic",
                                #[watch]
                                set_tooltip_text: Some(i18n::back(model.config.language)),
                                connect_clicked => AppMsg::BackToMain,
                            },

                            gtk::Label {
                                add_css_class: "just-title",
                                set_halign: gtk::Align::Start,
                                set_hexpand: true,
                                #[watch]
                                set_label: i18n::settings_title(model.config.language),
                            },
                        },

                        gtk::ScrolledWindow {
                            set_vexpand: true,
                            set_policy: (gtk::PolicyType::Never, gtk::PolicyType::Automatic),

                            gtk::Box {
                                set_orientation: gtk::Orientation::Vertical,
                                set_spacing: 10,

                                // Seção Aparência
                                gtk::Box {
                                    add_css_class: "just-about-card",
                                    set_orientation: gtk::Orientation::Vertical,
                                    set_spacing: 8,

                                    gtk::Label {
                                        add_css_class: "just-item-title",
                                        set_halign: gtk::Align::Start,
                                        #[watch]
                                        set_label: i18n::settings_appearance_section(model.config.language),
                                    },

                                    gtk::Label {
                                        add_css_class: "just-subtitle",
                                        set_halign: gtk::Align::Start,
                                        #[watch]
                                        set_label: i18n::settings_presets(model.config.language),
                                    },

                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_homogeneous: true,
                                        set_spacing: 6,
                                        gtk::Button {
                                            add_css_class: "just-action-btn",
                                            set_label: "Catppuccin",
                                            connect_clicked => AppMsg::ApplyPreset(ThemePreset::Catppuccin),
                                        },
                                        gtk::Button {
                                            add_css_class: "just-action-btn",
                                            set_label: "Tokyo Night",
                                            connect_clicked => AppMsg::ApplyPreset(ThemePreset::TokyoNight),
                                        },
                                    },
                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_homogeneous: true,
                                        set_spacing: 6,
                                        gtk::Button {
                                            add_css_class: "just-action-btn",
                                            set_label: "Nord",
                                            connect_clicked => AppMsg::ApplyPreset(ThemePreset::Nord),
                                        },
                                        gtk::Button {
                                            add_css_class: "just-action-btn",
                                            set_label: "Gruvbox",
                                            connect_clicked => AppMsg::ApplyPreset(ThemePreset::Gruvbox),
                                        },
                                    },

                                    gtk::Label {
                                        add_css_class: "just-subtitle",
                                        set_halign: gtk::Align::Start,
                                        #[watch]
                                        set_label: i18n::settings_colors(model.config.language),
                                    },

                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_spacing: 6,

                                        gtk::Entry {
                                            set_hexpand: true,
                                            set_buffer: &model.primary_color_buffer,
                                            connect_activate => AppMsg::PrimaryColorEdited,
                                        },
                                        gtk::Button {
                                            add_css_class: "just-icon-btn",
                                            set_icon_name: "color-select-symbolic",
                                            connect_clicked => AppMsg::ToggleColorPicker(ColorTarget::Primary),
                                        },
                                        gtk::Entry {
                                            set_hexpand: true,
                                            set_buffer: &model.secondary_color_buffer,
                                            connect_activate => AppMsg::SecondaryColorEdited,
                                        },
                                        gtk::Button {
                                            add_css_class: "just-icon-btn",
                                            set_icon_name: "color-select-symbolic",
                                            connect_clicked => AppMsg::ToggleColorPicker(ColorTarget::Secondary),
                                        },
                                    },

                                    gtk::Revealer {
                                        #[watch]
                                        set_reveal_child: model.active_color_target.is_some(),
                                        gtk::Box {
                                            add_css_class: "just-inline-box",
                                            set_orientation: gtk::Orientation::Vertical,
                                            append: &model.color_chooser,
                                        },
                                    },

                                    gtk::Label {
                                        add_css_class: "just-subtitle",
                                        set_halign: gtk::Align::Start,
                                        #[watch]
                                        set_label: i18n::settings_layout(model.config.language),
                                    },

                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_homogeneous: true,
                                        set_spacing: 6,

                                        #[name = "spin_radius"]
                                        gtk::SpinButton::with_range(0.0, 28.0, 1.0) {
                                            set_value: model.config.border_radius as f64,
                                            connect_value_changed[sender] => move |s| {
                                                sender.input(AppMsg::SetBorderRadius(s.value_as_int()));
                                            }
                                        },
                                        #[name = "spin_spacing"]
                                        gtk::SpinButton::with_range(2.0, 24.0, 1.0) {
                                            set_value: model.config.spacing as f64,
                                            connect_value_changed[sender] => move |s| {
                                                sender.input(AppMsg::SetSpacing(s.value_as_int()));
                                            }
                                        },
                                        #[name = "spin_padding"]
                                        gtk::SpinButton::with_range(0.0, 20.0, 1.0) {
                                            set_value: model.config.row_padding as f64,
                                            connect_value_changed[sender] => move |s| {
                                                sender.input(AppMsg::SetRowPadding(s.value_as_int()));
                                            }
                                        },
                                    },
                                },

                                // Seção Janela e Posição
                                gtk::Box {
                                    add_css_class: "just-about-card",
                                    set_orientation: gtk::Orientation::Vertical,
                                    set_spacing: 8,

                                    gtk::Label {
                                        add_css_class: "just-item-title",
                                        set_halign: gtk::Align::Start,
                                        #[watch]
                                        set_label: i18n::settings_position_section(model.config.language),
                                    },

                                    gtk::Label {
                                        add_css_class: "just-subtitle",
                                        set_halign: gtk::Align::Start,
                                        #[watch]
                                        set_label: i18n::settings_position(model.config.language),
                                    },

                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_homogeneous: true,
                                        set_spacing: 6,
                                        gtk::ToggleButton {
                                            add_css_class: "just-action-btn",
                                            set_label: "↖",
                                            #[watch]
                                            set_active: model.config.anchor == "top-left",
                                            connect_clicked => AppMsg::SetAnchor("top-left"),
                                        },
                                        gtk::ToggleButton {
                                            add_css_class: "just-action-btn",
                                            set_label: "↗",
                                            #[watch]
                                            set_active: model.config.anchor == "top-right",
                                            connect_clicked => AppMsg::SetAnchor("top-right"),
                                        },
                                        gtk::ToggleButton {
                                            add_css_class: "just-action-btn",
                                            set_label: "•",
                                            #[watch]
                                            set_active: model.config.anchor == "center",
                                            connect_clicked => AppMsg::SetAnchor("center"),
                                        },
                                        gtk::ToggleButton {
                                            add_css_class: "just-action-btn",
                                            set_label: "↙",
                                            #[watch]
                                            set_active: model.config.anchor == "bottom-left",
                                            connect_clicked => AppMsg::SetAnchor("bottom-left"),
                                        },
                                        gtk::ToggleButton {
                                            add_css_class: "just-action-btn",
                                            set_label: "↘",
                                            #[watch]
                                            set_active: model.config.anchor == "bottom-right",
                                            connect_clicked => AppMsg::SetAnchor("bottom-right"),
                                        },
                                    },

                                    gtk::Label {
                                        add_css_class: "just-subtitle",
                                        set_halign: gtk::Align::Start,
                                        #[watch]
                                        set_label: i18n::settings_margins(model.config.language),
                                    },

                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_homogeneous: true,
                                        set_spacing: 6,

                                        #[name = "spin_margin_top"]
                                        gtk::SpinButton::with_range(0.0, 200.0, 1.0) {
                                            set_value: model.config.margin_top as f64,
                                            connect_value_changed[sender] => move |s| {
                                                sender.input(AppMsg::SetMarginTop(s.value_as_int()));
                                            }
                                        },
                                        #[name = "spin_margin_right"]
                                        gtk::SpinButton::with_range(0.0, 200.0, 1.0) {
                                            set_value: model.config.margin_right as f64,
                                            connect_value_changed[sender] => move |s| {
                                                sender.input(AppMsg::SetMarginRight(s.value_as_int()));
                                            }
                                        },
                                        #[name = "spin_margin_bottom"]
                                        gtk::SpinButton::with_range(0.0, 200.0, 1.0) {
                                            set_value: model.config.margin_bottom as f64,
                                            connect_value_changed[sender] => move |s| {
                                                sender.input(AppMsg::SetMarginBottom(s.value_as_int()));
                                            }
                                        },
                                        #[name = "spin_margin_left"]
                                        gtk::SpinButton::with_range(0.0, 200.0, 1.0) {
                                            set_value: model.config.margin_left as f64,
                                            connect_value_changed[sender] => move |s| {
                                                sender.input(AppMsg::SetMarginLeft(s.value_as_int()));
                                            }
                                        },
                                    },
                                },

                                // Seção Comportamento
                                gtk::Box {
                                    add_css_class: "just-about-card",
                                    set_orientation: gtk::Orientation::Vertical,
                                    set_spacing: 8,

                                    gtk::Label {
                                        add_css_class: "just-item-title",
                                        set_halign: gtk::Align::Start,
                                        #[watch]
                                        set_label: i18n::settings_behavior_section(model.config.language),
                                    },

                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_spacing: 8,

                                        gtk::Label {
                                            add_css_class: "just-subtitle",
                                            set_halign: gtk::Align::Start,
                                            set_hexpand: true,
                                            #[watch]
                                            set_label: i18n::settings_min_brightness(model.config.language),
                                        },

                                        #[name = "spin_min_brightness"]
                                        gtk::SpinButton::with_range(0.0, 50.0, 1.0) {
                                            set_value: model.config.min_brightness_percent as f64,
                                            connect_value_changed[sender] => move |s| {
                                                sender.input(AppMsg::SetMinBrightness(s.value_as_int().clamp(0, 50) as u8));
                                            }
                                        },
                                    },

                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_spacing: 8,

                                        gtk::Label {
                                            add_css_class: "just-subtitle",
                                            set_halign: gtk::Align::Start,
                                            set_hexpand: true,
                                            #[watch]
                                            set_label: i18n::settings_close_on_focus(model.config.language),
                                        },

                                        gtk::Switch {
                                            set_valign: gtk::Align::Center,
                                            #[watch]
                                            set_active: model.config.close_on_focus_loss,
                                            connect_state_set[sender] => move |_, state| {
                                                sender.input(AppMsg::SetCloseOnFocusLoss(state));
                                                gtk::glib::Propagation::Proceed
                                            }
                                        },
                                    },
                                },

                                // Seção Arquivos
                                gtk::Box {
                                    add_css_class: "just-about-card",
                                    set_orientation: gtk::Orientation::Vertical,
                                    set_spacing: 6,

                                    gtk::Label {
                                        add_css_class: "just-item-title",
                                        set_halign: gtk::Align::Start,
                                        #[watch]
                                        set_label: i18n::settings_files_section(model.config.language),
                                    },

                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_spacing: 6,
                                        set_homogeneous: true,

                                        gtk::Button {
                                            add_css_class: "just-action-btn",
                                            #[watch]
                                            set_label: i18n::menu_open_config(model.config.language),
                                            connect_clicked => AppMsg::OpenConfigFile,
                                        },
                                        gtk::Button {
                                            add_css_class: "just-action-btn",
                                            #[watch]
                                            set_label: i18n::menu_open_style(model.config.language),
                                            connect_clicked => AppMsg::OpenStyleFile,
                                        },
                                    },

                                    gtk::Button {
                                        add_css_class: "just-action-btn",
                                        #[watch]
                                        set_label: i18n::settings_reload_css(model.config.language),
                                        connect_clicked => AppMsg::ReloadCss,
                                    },

                                    gtk::Button {
                                        add_css_class: "just-connect-btn",
                                        #[watch]
                                        set_label: i18n::settings_apply_global(model.config.language),
                                        connect_clicked => AppMsg::ApplyGlobalStyle,
                                    },
                                },

                                gtk::Label {
                                    add_css_class: "just-status",
                                    set_halign: gtk::Align::Start,
                                    set_wrap: true,
                                    #[watch]
                                    set_visible: model.settings_feedback.is_some(),
                                    #[watch]
                                    set_label: model.settings_feedback.as_deref().unwrap_or(""),
                                },
                            },
                        },
                    },

                    // ==================== ABOUT PAGE ====================
                    add_named[Some("about")] = &gtk::Box {
                        set_orientation: gtk::Orientation::Vertical,
                        set_margin_all: 14,
                        #[watch]
                        set_spacing: model.config.spacing,

                        gtk::Box {
                            set_orientation: gtk::Orientation::Horizontal,
                            set_spacing: 8,

                            gtk::Button {
                                add_css_class: "just-icon-btn",
                                set_icon_name: "go-previous-symbolic",
                                #[watch]
                                set_tooltip_text: Some(i18n::back(model.config.language)),
                                connect_clicked => AppMsg::BackToMain,
                            },

                            gtk::Label {
                                add_css_class: "just-title",
                                set_halign: gtk::Align::Start,
                                set_hexpand: true,
                                #[watch]
                                set_label: i18n::about_title(model.config.language),
                            },
                        },

                        gtk::Box {
                            set_orientation: gtk::Orientation::Vertical,
                            set_vexpand: true,
                            set_valign: gtk::Align::Center,

                            gtk::Box {
                                add_css_class: "just-about-card",
                                set_orientation: gtk::Orientation::Vertical,
                                set_halign: gtk::Align::Center,
                                set_spacing: 10,

                                gtk::Image {
                                    set_icon_name: Some("battery-good-charging-symbolic"),
                                    set_pixel_size: 48,
                                    add_css_class: "just-item-icon",
                                },

                                gtk::Label {
                                    add_css_class: "just-title",
                                    set_label: "Just-Battery-Menu",
                                },

                                gtk::Label {
                                    add_css_class: "just-subtitle",
                                    set_label: concat!("v", env!("CARGO_PKG_VERSION")),
                                },

                                gtk::Label {
                                    add_css_class: "just-status",
                                    set_justify: gtk::Justification::Center,
                                    set_wrap: true,
                                    #[watch]
                                    set_label: i18n::about_description(model.config.language),
                                },

                                gtk::Label {
                                    add_css_class: "just-subtitle",
                                    set_label: "Rust · GTK4 · Relm4 · zbus · layer-shell",
                                },

                                gtk::LinkButton {
                                    set_label: "GitHub — Just-My",
                                    set_uri: REPO_URL,
                                    connect_activate_link => |_| {
                                        open_uri_safe(REPO_URL);
                                        gtk::glib::Propagation::Stop
                                    }
                                },
                            },
                        },
                    },
                },
            }
        }
    }

    fn init(
        config: Self::Init,
        root: Self::Root,
        sender: ComponentSender<Self>,
    ) -> ComponentParts<Self> {
        config::apply_css(&config);
        configure_layer_shell(&root, &config.core, "just-battery-menu");

        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        spawn_backend_worker(cmd_rx, config.clone(), sender.clone());

        let color_chooser = gtk::ColorChooserWidget::builder()
            .show_editor(true)
            .use_alpha(false)
            .build();

        let primary_color_buffer = gtk::EntryBuffer::new(Some(config.primary_color.as_str()));
        let secondary_color_buffer = gtk::EntryBuffer::new(Some(config.secondary_color.as_str()));
        let close_on_focus_loss_flag = Rc::new(Cell::new(config.close_on_focus_loss));
        let syncing_ui = Rc::new(Cell::new(false));

        let mut model = BatteryApp {
            config,
            cmd_tx,
            active_page: ActivePage::Main,
            snapshot: SystemSnapshot::default(),
            syncing_ui: Rc::clone(&syncing_ui),
            status_message: None,
            settings_feedback: None,
            primary_color_buffer,
            secondary_color_buffer,
            active_color_target: None,
            color_chooser,
            close_on_focus_loss_flag: Rc::clone(&close_on_focus_loss_flag),
            window: Some(root.clone()),
            menu_popover: None,
            brightness_scale: None,
            conservation_switch: None,
        };

        let widgets = view_output!();

        model.menu_popover = widgets.menu_button.popover();
        model.brightness_scale = Some(widgets.brightness_scale.clone());
        model.conservation_switch = Some(widgets.conservation_switch.clone());

        // Conectar ColorChooser inline
        let sender_color = sender.clone();
        model.color_chooser.connect_rgba_notify(move |chooser| {
            sender_color.input(AppMsg::ColorPickerChanged(chooser.rgba()));
        });

        // Conectar slider de brilho evitando loops durante sincronização programática
        let syncing_scale = Rc::clone(&syncing_ui);
        let sender_scale = sender.clone();
        widgets.brightness_scale.connect_value_changed(move |scale| {
            if !syncing_scale.get() {
                let pct = scale.value().round().clamp(0.0, 100.0) as u8;
                sender_scale.input(AppMsg::BrightnessChanged(pct));
            }
        });

        // Conectar switch de modo conservação
        let syncing_sw = Rc::clone(&syncing_ui);
        let sender_sw = sender.clone();
        widgets
            .conservation_switch
            .connect_state_set(move |_, state| {
                if !syncing_sw.get() {
                    sender_sw.input(AppMsg::ToggleConservation(state));
                }
                gtk::glib::Propagation::Proceed
            });

        // Proteger SpinButtons contra scroll acidental
        disable_scroll_until_focused(&widgets.spin_margin_top);
        disable_scroll_until_focused(&widgets.spin_margin_right);
        disable_scroll_until_focused(&widgets.spin_margin_bottom);
        disable_scroll_until_focused(&widgets.spin_margin_left);
        disable_scroll_until_focused(&widgets.spin_radius);
        disable_scroll_until_focused(&widgets.spin_spacing);
        disable_scroll_until_focused(&widgets.spin_padding);
        disable_scroll_until_focused(&widgets.spin_min_brightness);

        // Esc em dois níveis + fechamento por perda de foco
        if let Some(popover) = widgets.menu_button.popover() {
            let sender_esc = sender.clone();
            setup_close_handlers(&root, &popover, &close_on_focus_loss_flag, move || {
                sender_esc.input(AppMsg::EscapePressed);
            });
        }

        // Shutdown limpo ao fechar a janela
        let tx_close = model.cmd_tx.clone();
        root.connect_close_request(move |_| {
            let (ack_tx, ack_rx) = std_mpsc::sync_channel(1);
            let _ = tx_close.send(BackendCmd::Shutdown(ack_tx));
            let _ = ack_rx.recv_timeout(Duration::from_millis(500));
            gtk::glib::Propagation::Proceed
        });

        // Guardar referências para atualizar slider/switch sem loop via glib
        let scale_weak = widgets.brightness_scale.downgrade();
        let switch_weak = widgets.conservation_switch.downgrade();
        let sync_cell = Rc::clone(&syncing_ui);
        let _ = (scale_weak, switch_weak, sync_cell);

        ComponentParts { model, widgets }
    }

    fn update(&mut self, msg: Self::Input, _sender: ComponentSender<Self>) {
        match msg {
            AppMsg::Snapshot(snap) => {
                self.snapshot = snap;
                self.sync_controls();
            }
            AppMsg::BrightnessUpdated(res) => match res {
                Ok(info) => {
                    self.snapshot.brightness = Some(info);
                    self.sync_controls();
                    self.status_message = None;
                }
                Err(e) => {
                    self.status_message = Some(e);
                }
            },
            AppMsg::ActionResult(res) => match res {
                Ok(message) => {
                    self.status_message = Some(message);
                }
                Err(e) => {
                    self.status_message = Some(e);
                    let _ = self.cmd_tx.send(BackendCmd::Refresh);
                }
            },
            AppMsg::Refresh => {
                let _ = self.cmd_tx.send(BackendCmd::Refresh);
            }
            AppMsg::BrightnessChanged(pct) => {
                let clamped = pct.clamp(self.config.min_brightness_percent, 100);
                if let Some(info) = &mut self.snapshot.brightness {
                    info.current = info.value_for_percent(clamped);
                }
                self.sync_controls();
                let _ = self.cmd_tx.send(BackendCmd::SetBrightnessPercent(clamped));
            }
            AppMsg::SetPowerProfile(profile) => {
                if self.is_profile_active(profile) {
                    return;
                }
                let _ = self
                    .cmd_tx
                    .send(BackendCmd::SetPowerProfile(profile.to_string()));
            }
            AppMsg::ToggleConservation(enabled) => {
                let _ = self.cmd_tx.send(BackendCmd::SetConservation(enabled));
            }
            AppMsg::OpenSettings => {
                if let Some(popover) = &self.menu_popover {
                    popover.popdown();
                }
                self.settings_feedback = None;
                self.active_page = ActivePage::Settings;
            }
            AppMsg::OpenAbout => {
                if let Some(popover) = &self.menu_popover {
                    popover.popdown();
                }
                self.active_page = ActivePage::About;
            }
            AppMsg::BackToMain => {
                self.active_color_target = None;
                self.active_page = ActivePage::Main;
            }
            AppMsg::OpenConfigFile => {
                if let Some(popover) = &self.menu_popover {
                    popover.popdown();
                }
                if let Some((_, cfg_path, _)) = config::paths() {
                    open_file_safe(&cfg_path);
                }
            }
            AppMsg::OpenStyleFile => {
                if let Some(popover) = &self.menu_popover {
                    popover.popdown();
                }
                if let Some((_, _, style_path)) = config::paths() {
                    open_file_safe(&style_path);
                }
            }
            AppMsg::ReloadCss => {
                config::apply_css(&self.config);
                self.settings_feedback =
                    Some(i18n::settings_css_reloaded(self.config.language).to_string());
            }
            AppMsg::ToggleLanguage => {
                self.config.language = match self.config.language {
                    Language::Pt => Language::En,
                    Language::En => Language::Pt,
                };
                self.config.save();
            }
            AppMsg::ApplyPreset(preset) => {
                self.config.apply_preset(preset);
                self.primary_color_buffer
                    .set_text(self.config.primary_color.as_str());
                self.secondary_color_buffer
                    .set_text(self.config.secondary_color.as_str());
                config::apply_css(&self.config);
                self.save_and_feedback();
            }
            AppMsg::SetAnchor(anchor) => {
                self.config.anchor = anchor.to_string();
                if let Some(win) = &self.window {
                    apply_layer_anchor(win, &self.config.core);
                }
                self.save_and_feedback();
            }
            AppMsg::SetMarginTop(v) => {
                self.config.margin_top = v;
                if let Some(win) = &self.window {
                    apply_layer_anchor(win, &self.config.core);
                }
                self.save_and_feedback();
            }
            AppMsg::SetMarginRight(v) => {
                self.config.margin_right = v;
                if let Some(win) = &self.window {
                    apply_layer_anchor(win, &self.config.core);
                }
                self.save_and_feedback();
            }
            AppMsg::SetMarginBottom(v) => {
                self.config.margin_bottom = v;
                if let Some(win) = &self.window {
                    apply_layer_anchor(win, &self.config.core);
                }
                self.save_and_feedback();
            }
            AppMsg::SetMarginLeft(v) => {
                self.config.margin_left = v;
                if let Some(win) = &self.window {
                    apply_layer_anchor(win, &self.config.core);
                }
                self.save_and_feedback();
            }
            AppMsg::SetBorderRadius(v) => {
                self.config.border_radius = v;
                config::apply_css(&self.config);
                self.save_and_feedback();
            }
            AppMsg::SetSpacing(v) => {
                self.config.spacing = v;
                config::apply_css(&self.config);
                self.save_and_feedback();
            }
            AppMsg::SetRowPadding(v) => {
                self.config.row_padding = v;
                config::apply_css(&self.config);
                self.save_and_feedback();
            }
            AppMsg::SetMinBrightness(v) => {
                self.config.min_brightness_percent = v;
                if let Some(scale) = &self.brightness_scale {
                    scale.set_range(v as f64, 100.0);
                }
                self.sync_controls();
                self.save_and_feedback();
            }
            AppMsg::SetCloseOnFocusLoss(val) => {
                self.config.close_on_focus_loss = val;
                self.close_on_focus_loss_flag.set(val);
                self.save_and_feedback();
            }
            AppMsg::PrimaryColorEdited => {
                self.config.primary_color = self.primary_color_buffer.text().to_string();
                config::apply_css(&self.config);
                self.save_and_feedback();
            }
            AppMsg::SecondaryColorEdited => {
                self.config.secondary_color = self.secondary_color_buffer.text().to_string();
                config::apply_css(&self.config);
                self.save_and_feedback();
            }
            AppMsg::ToggleColorPicker(target) => {
                if self.active_color_target == Some(target) {
                    self.active_color_target = None;
                } else {
                    self.active_color_target = Some(target);
                    let current = match target {
                        ColorTarget::Primary => &self.config.primary_color,
                        ColorTarget::Secondary => &self.config.secondary_color,
                    };
                    if let Ok(rgba) = gdk::RGBA::parse(current) {
                        self.color_chooser.set_rgba(&rgba);
                    }
                }
            }
            AppMsg::ColorPickerChanged(rgba) => {
                let hex = rgba_to_hex(&rgba);
                match self.active_color_target {
                    Some(ColorTarget::Primary) => {
                        self.config.primary_color = hex.clone();
                        self.primary_color_buffer.set_text(&hex);
                        config::apply_css(&self.config);
                        self.save_and_feedback();
                    }
                    Some(ColorTarget::Secondary) => {
                        self.config.secondary_color = hex.clone();
                        self.secondary_color_buffer.set_text(&hex);
                        config::apply_css(&self.config);
                        self.save_and_feedback();
                    }
                    None => {}
                }
            }
            AppMsg::ApplyGlobalStyle => {
                self.config.save_global();
                self.settings_feedback =
                    Some(i18n::settings_saved_global(self.config.language).to_string());
            }
            AppMsg::CloseWindow => {
                if let Some(win) = &self.window {
                    win.close();
                }
            }
            AppMsg::EscapePressed => {
                if self.active_page != ActivePage::Main {
                    self.active_color_target = None;
                    self.active_page = ActivePage::Main;
                } else if let Some(win) = &self.window {
                    win.close();
                }
            }
        }
    }
}

impl BatteryApp {
    fn save_and_feedback(&mut self) {
        self.config.save();
        self.settings_feedback = Some(i18n::settings_saved_local(self.config.language).to_string());
    }

    fn sync_controls(&self) {
        self.syncing_ui.set(true);
        if let Some(info) = &self.snapshot.brightness
            && let Some(scale) = &self.brightness_scale
        {
            scale.set_value(info.percent().max(self.config.min_brightness_percent) as f64);
        }
        if let Some(cons) = &self.snapshot.conservation
            && let Some(sw) = &self.conservation_switch
        {
            sw.set_active(cons.enabled);
        }
        self.syncing_ui.set(false);
    }

    fn header_subtitle(&self) -> String {
        let lang = self.config.language;
        match (&self.snapshot.battery, &self.snapshot.brightness) {
            (Some(bat), Some(bri)) => format!(
                "{:.0}% · {} · {}%",
                bat.percentage,
                self.battery_state_label(),
                bri.percent()
            ),
            (Some(bat), None) => format!("{:.0}% · {}", bat.percentage, self.battery_state_label()),
            (None, Some(bri)) => format!("{}%", bri.percent()),
            (None, None) => i18n::battery_unavailable(lang).to_string(),
        }
    }

    fn battery_icon_name(&self) -> &'static str {
        self.snapshot
            .battery
            .as_ref()
            .map(battery::BatteryInfo::icon_name)
            .unwrap_or("battery-missing-symbolic")
    }

    fn battery_title(&self) -> String {
        match &self.snapshot.battery {
            Some(bat) => format!("{:.0}%", bat.percentage),
            None => i18n::battery_section(self.config.language).to_string(),
        }
    }

    fn battery_state_label(&self) -> &'static str {
        let lang = self.config.language;
        match self.snapshot.battery.as_ref().map(|b| b.state) {
            Some(BatteryState::Charging) => i18n::battery_state_charging(lang),
            Some(BatteryState::Discharging) => i18n::battery_state_discharging(lang),
            Some(BatteryState::Empty) => i18n::battery_state_empty(lang),
            Some(BatteryState::FullyCharged) => i18n::battery_state_full(lang),
            Some(BatteryState::PendingCharge) => i18n::battery_state_pending_charge(lang),
            Some(BatteryState::PendingDischarge) => i18n::battery_state_pending_discharge(lang),
            _ => i18n::battery_state_unknown(lang),
        }
    }

    fn battery_detail_label(&self) -> String {
        let lang = self.config.language;
        let Some(bat) = &self.snapshot.battery else {
            return i18n::battery_unavailable(lang).to_string();
        };

        let mut parts = Vec::new();
        match bat.state {
            BatteryState::Charging | BatteryState::PendingCharge => {
                if let Some(d) = battery::format_duration(bat.time_to_full_secs) {
                    parts.push(i18n::time_to_full(lang, &d));
                }
            }
            BatteryState::Discharging => {
                if let Some(d) = battery::format_duration(bat.time_to_empty_secs) {
                    parts.push(i18n::time_to_empty(lang, &d));
                }
            }
            _ => {}
        }

        if bat.energy_rate_watts > 0.05 {
            parts.push(format!("{:.1} W", bat.energy_rate_watts));
        }

        if parts.is_empty() {
            self.battery_state_label().to_string()
        } else {
            parts.join(" · ")
        }
    }

    fn brightness_percent_label(&self) -> String {
        match &self.snapshot.brightness {
            Some(bri) => format!("{}%", bri.percent()),
            None => "—".to_string(),
        }
    }

    fn is_profile_active(&self, name: &str) -> bool {
        self.snapshot
            .power
            .as_ref()
            .is_some_and(|p| p.active_profile == name)
    }

    fn has_profile(&self, name: &str) -> bool {
        self.snapshot
            .power
            .as_ref()
            .is_some_and(|p| p.available_profiles.iter().any(|x| x == name))
    }
}

fn spawn_backend_worker(
    mut cmd_rx: mpsc::UnboundedReceiver<BackendCmd>,
    config: AppConfig,
    sender: ComponentSender<BatteryApp>,
) {
    let lang = config.language;
    thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Runtime::new() else {
            tracing::error!("Falha ao inicializar runtime Tokio");
            return;
        };

        rt.block_on(async move {
            let Ok(conn) = backend::connect_system().await else {
                sender.input(AppMsg::ActionResult(Err(
                    "Falha ao conectar ao D-Bus do sistema".to_string(),
                )));
                return;
            };

            let send_snapshot = |c: zbus::Connection, cfg: AppConfig, s: ComponentSender<BatteryApp>| {
                tokio::spawn(async move {
                    let snap = backend::collect_snapshot(&c, &cfg).await;
                    s.input(AppMsg::Snapshot(snap));
                });
            };

            // Snapshot inicial
            send_snapshot(conn.clone(), config.clone(), sender.clone());

            // Assina sinais D-Bus de PowerProfiles e UPower DisplayDevice para atualização reativa
            let rule_pp = MatchRule::builder()
                .msg_type(zbus::message::Type::Signal)
                .interface("org.freedesktop.DBus.Properties")
                .and_then(|b| b.member("PropertiesChanged"))
                .and_then(|b| b.path(power::PATH))
                .ok()
                .map(|b| b.build());

            let rule_upower = MatchRule::builder()
                .msg_type(zbus::message::Type::Signal)
                .interface("org.freedesktop.DBus.Properties")
                .and_then(|b| b.member("PropertiesChanged"))
                .and_then(|b| b.path(battery::DISPLAY_DEVICE_PATH))
                .ok()
                .map(|b| b.build());

            let mut stream_pp = match rule_pp {
                Some(r) => zbus::MessageStream::for_match_rule(r, &conn, None).await.ok(),
                None => None,
            };
            let mut stream_upower = match rule_upower {
                Some(r) => zbus::MessageStream::for_match_rule(r, &conn, None).await.ok(),
                None => None,
            };

            loop {
                tokio::select! {
                    Some(cmd) = cmd_rx.recv() => {
                        match cmd {
                            BackendCmd::Refresh => {
                                send_snapshot(conn.clone(), config.clone(), sender.clone());
                            }
                            BackendCmd::SetBrightnessPercent(pct) => {
                                let c = conn.clone();
                                let preferred = if config.backlight_device.is_empty() {
                                    None
                                } else {
                                    Some(config.backlight_device.clone())
                                };
                                let s = sender.clone();
                                tokio::spawn(async move {
                                    let res = backlight::set_brightness_percent(
                                        &c,
                                        preferred.as_deref(),
                                        pct,
                                    ).await;
                                    s.input(AppMsg::BrightnessUpdated(res));
                                });
                            }
                            BackendCmd::SetPowerProfile(profile) => {
                                let c = conn.clone();
                                let cfg = config.clone();
                                let s = sender.clone();
                                tokio::spawn(async move {
                                    match power::set_power_profile(&c, &profile).await {
                                        Ok(()) => {
                                            let snap = backend::collect_snapshot(&c, &cfg).await;
                                            s.input(AppMsg::Snapshot(snap));
                                            s.input(AppMsg::ActionResult(Ok(
                                                i18n::profile_changed_msg(lang, &profile),
                                            )));
                                        }
                                        Err(e) => {
                                            s.input(AppMsg::ActionResult(Err(e)));
                                        }
                                    }
                                });
                            }
                            BackendCmd::SetConservation(enabled) => {
                                let c = conn.clone();
                                let cfg = config.clone();
                                let s = sender.clone();
                                tokio::spawn(async move {
                                    let path = cfg.conservation_path.clone();
                                    let on_cmd = cfg.conservation_on_cmd.clone();
                                    let off_cmd = cfg.conservation_off_cmd.clone();
                                    let res = tokio::task::spawn_blocking(move || {
                                        conservation::set_conservation(&path, &on_cmd, &off_cmd, enabled)
                                    }).await;

                                    match res {
                                        Ok(Ok(())) => {
                                            let snap = backend::collect_snapshot(&c, &cfg).await;
                                            s.input(AppMsg::Snapshot(snap));
                                            let msg = if enabled {
                                                i18n::conservation_enabled_msg(lang)
                                            } else {
                                                i18n::conservation_disabled_msg(lang)
                                            };
                                            s.input(AppMsg::ActionResult(Ok(msg.to_string())));
                                        }
                                        Ok(Err(e)) => {
                                            s.input(AppMsg::ActionResult(Err(e)));
                                        }
                                        Err(e) => {
                                            s.input(AppMsg::ActionResult(Err(e.to_string())));
                                        }
                                    }
                                });
                            }
                            BackendCmd::Shutdown(ack) => {
                                let _ = ack.send(());
                                break;
                            }
                        }
                    }
                    Some(_) = async {
                        match stream_pp.as_mut() {
                            Some(s) => s.next().await,
                            None => std::future::pending().await,
                        }
                    } => {
                        send_snapshot(conn.clone(), config.clone(), sender.clone());
                    }
                    Some(_) = async {
                        match stream_upower.as_mut() {
                            Some(s) => s.next().await,
                            None => std::future::pending().await,
                        }
                    } => {
                        send_snapshot(conn.clone(), config.clone(), sender.clone());
                    }
                }
            }
        });
    });
}

pub fn run_gui(config: AppConfig) {
    let app = RelmApp::new("dev.thaylor.JustBatteryMenu");
    app.with_args(vec!["just-battery-menu".to_string()])
        .run::<BatteryApp>(config);
}
