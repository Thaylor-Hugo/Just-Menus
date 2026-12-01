mod device_row;
mod paired_row;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc as std_mpsc;
use std::thread;
use std::time::Duration;

use futures::StreamExt;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use relm4::factory::FactoryVecDeque;
use relm4::gtk;
use relm4::gtk::gdk;
use relm4::gtk::gio;
use relm4::gtk::prelude::*;
use relm4::prelude::*;
use tokio::sync::{mpsc, oneshot};
use zbus::MatchRule;
use zbus::zvariant::ObjectPath;

use crate::config::{self, AppConfig, DiscoverableMode};
use crate::dbus;
use crate::dbus::agent::{AgentError, AgentEvent, register_agent, unregister_agent};
use crate::dbus::bluetooth::{AdapterInfo, BluetoothDevice, BluetoothManager, BluetoothSnapshot};
use crate::i18n::{self, Language};
use device_row::{DeviceRow, DeviceRowInit, DeviceRowMsg, DeviceRowOutput};
use paired_row::{PairedRow, PairedRowInit, PairedRowMsg, PairedRowOutput};

const REPO_URL: &str = env!("CARGO_PKG_REPOSITORY");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivePage {
    Main,
    PairedDevices,
    Settings,
    About,
}

impl ActivePage {
    fn stack_name(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::PairedDevices => "paired",
            Self::Settings => "settings",
            Self::About => "about",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemePreset {
    Catppuccin,
    TokyoNight,
    Nord,
    Gruvbox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorTarget {
    Primary,
    Secondary,
}

#[derive(Debug)]
pub enum PairingPrompt {
    ConfirmPasskey { device_label: String, passkey: u32 },
    EnterPin { device_label: String },
    EnterPasskey { device_label: String },
    DisplayPin { device_label: String, pincode: String },
    DisplayPasskey { device_label: String, passkey: u32, entered: u16 },
    Authorize { device_label: String, detail: Option<String> },
}

#[derive(Debug)]
pub enum PairingReply {
    Confirm(bool),
    Text(Option<String>),
}

#[derive(Debug)]
enum BackendCmd {
    SetPowered(bool),
    ToggleDiscovery,
    ToggleDiscoverable,
    ApplyVisibilityPolicy {
        mode: DiscoverableMode,
        timeout_secs: u32,
    },
    SetAdapterAlias(String),
    SelectAdapter(String),
    Connect(String),
    Disconnect(String),
    Pair { path: String, auto_trust: bool },
    Remove(String),
    RenameDevice { path: String, alias: String },
    SetTrusted { path: String, trusted: bool },
    SetBlocked { path: String, blocked: bool },
    RespondPairing(PairingReply),
    Shutdown(std_mpsc::SyncSender<()>),
}

#[allow(deprecated)]
pub struct BluetoothApp {
    config: AppConfig,
    cmd_tx: mpsc::UnboundedSender<BackendCmd>,
    active_page: ActivePage,
    devices_factory: FactoryVecDeque<DeviceRow>,
    paired_factory: FactoryVecDeque<PairedRow>,
    snapshot: BluetoothSnapshot,
    expanded_path: Option<String>,
    expanded_paired_path: Option<String>,
    busy: bool,
    status_message: Option<String>,
    settings_feedback: Option<String>,
    pairing_prompt: Option<PairingPrompt>,
    pairing_entry: gtk::EntryBuffer,
    adapter_alias_buffer: gtk::EntryBuffer,
    primary_color_buffer: gtk::EntryBuffer,
    secondary_color_buffer: gtk::EntryBuffer,
    active_color_target: Option<ColorTarget>,
    color_chooser: gtk::ColorChooserWidget,
    close_on_focus_loss_flag: Rc<Cell<bool>>,
}

#[derive(Debug)]
pub enum AppMsg {
    Navigate(ActivePage),
    SnapshotUpdated(BluetoothSnapshot),
    BackendStatus(Option<String>),
    BackendError(String),
    SetBusy(bool),
    ConnectedSuccess,
    AgentPrompt(Option<PairingPrompt>),
    PowerSwitchChanged(bool),
    ToggleScan,
    ToggleVisibility,
    DeviceRow(DeviceRowOutput),
    PairedRow(PairedRowOutput),
    PairingConfirm(bool),
    PairingSubmitText,
    PairingCancelText,
    SaveAdapterAlias,
    SelectAdapter(String),
    SetVisibilityMode(DiscoverableMode),
    SetTempTimeout(u32),
    SetAutoTrust(bool),
    SetShowUnnamed(bool),
    SetAutoScanOnOpen(bool),
    ToggleLanguage,
    ApplyThemePreset(ThemePreset),
    ApplyPrimaryColor,
    ApplySecondaryColor,
    ToggleColorPicker(ColorTarget),
    ColorPickerChanged,
    SetBorderRadius(i32),
    SetSpacing(i32),
    SetRowPadding(i32),
    SetAnchor(String),
    SetMarginTop(i32),
    SetMarginRight(i32),
    SetMarginBottom(i32),
    SetMarginLeft(i32),
    SetCloseOnConnect(bool),
    SetCloseOnFocusLoss(bool),
    OpenConfigFile,
    OpenStyleFile,
    ReloadCss,
    EscapePressed,
    CloseRequested,
}

#[allow(deprecated)]
#[relm4::component(pub)]
impl SimpleComponent for BluetoothApp {
    type Init = AppConfig;
    type Input = AppMsg;
    type Output = ();

    view! {
        #[root]
        #[name = "main_window"]
        gtk::Window {
            set_default_width: model.config.window_width,
            set_default_height: model.config.window_height,
            add_css_class: "bt-menu-window",

            #[name = "shell"]
            gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                add_css_class: "bt-menu-shell",

                #[name = "stack"]
                gtk::Stack {
                    set_transition_type: gtk::StackTransitionType::SlideLeftRight,
                    set_transition_duration: 180,
                    set_vexpand: true,
                    set_hexpand: true,
                    #[watch]
                    set_visible_child_name: model.active_page.stack_name(),

                    // ==================== PÁGINA PRINCIPAL ====================
                    add_named[Some("main")] = &gtk::Box {
                        set_orientation: gtk::Orientation::Vertical,
                        #[watch]
                        set_spacing: model.config.spacing,
                        set_margin_all: 14,

                        // Cabeçalho
                        gtk::Box {
                            set_orientation: gtk::Orientation::Horizontal,
                            set_spacing: 6,

                            gtk::Box {
                                set_orientation: gtk::Orientation::Vertical,
                                set_hexpand: true,
                                set_spacing: 2,

                                gtk::Label {
                                    #[watch]
                                    set_label: model
                                        .snapshot
                                        .active_adapter
                                        .as_ref()
                                        .map(|a| a.alias.as_str())
                                        .unwrap_or_else(|| i18n::t(model.config.language).app_title),
                                    set_halign: gtk::Align::Start,
                                    set_ellipsize: gtk::pango::EllipsizeMode::End,
                                    add_css_class: "bt-title",
                                },

                                gtk::Label {
                                    #[watch]
                                    set_label: &header_status_text(
                                        &model.snapshot,
                                        model.status_message.as_deref(),
                                        model.config.language,
                                    ),
                                    set_halign: gtk::Align::Start,
                                    set_ellipsize: gtk::pango::EllipsizeMode::End,
                                    add_css_class: "bt-status",
                                },
                            },

                            gtk::Button {
                                add_css_class: "bt-icon-btn",
                                set_valign: gtk::Align::Center,
                                #[watch]
                                set_tooltip_text: Some(i18n::t(model.config.language).visibility_tooltip),
                                #[watch]
                                set_sensitive: adapter_powered(&model.snapshot),
                                connect_clicked => AppMsg::ToggleVisibility,

                                gtk::Image {
                                    set_halign: gtk::Align::Center,
                                    set_valign: gtk::Align::Center,
                                    #[watch]
                                    set_icon_name: Some(if adapter_discoverable(&model.snapshot) {
                                        "view-reveal-symbolic"
                                    } else {
                                        "view-conceal-symbolic"
                                    }),
                                },
                            },

                            gtk::Button {
                                add_css_class: "bt-icon-btn",
                                set_valign: gtk::Align::Center,
                                #[watch]
                                set_tooltip_text: Some(i18n::t(model.config.language).scan_tooltip),
                                #[watch]
                                set_sensitive: adapter_powered(&model.snapshot),
                                connect_clicked => AppMsg::ToggleScan,

                                gtk::Box {
                                    set_orientation: gtk::Orientation::Horizontal,
                                    set_halign: gtk::Align::Center,
                                    set_valign: gtk::Align::Center,
                                    gtk::Image {
                                        set_icon_name: Some("view-refresh-symbolic"),
                                        set_halign: gtk::Align::Center,
                                        set_valign: gtk::Align::Center,
                                        #[watch]
                                        set_visible: !adapter_discovering(&model.snapshot),
                                    },
                                    gtk::Spinner {
                                        set_halign: gtk::Align::Center,
                                        set_valign: gtk::Align::Center,
                                        #[watch]
                                        set_visible: adapter_discovering(&model.snapshot),
                                        #[watch]
                                        set_spinning: adapter_discovering(&model.snapshot),
                                    },
                                },
                            },

                            #[name = "power_switch"]
                            gtk::Switch {
                                set_valign: gtk::Align::Center,
                                #[watch]
                                set_sensitive: model.snapshot.active_adapter.is_some(),
                                connect_state_set[sender] => move |_, state| {
                                    sender.input(AppMsg::PowerSwitchChanged(state));
                                    gtk::glib::Propagation::Proceed
                                },
                            },

                            gtk::Button {
                                add_css_class: "bt-icon-btn",
                                #[watch]
                                set_label: match model.config.language {
                                    Language::Pt => "PT",
                                    Language::En => "EN",
                                },
                                #[watch]
                                set_tooltip_text: Some(i18n::t(model.config.language).language_tooltip),
                                set_valign: gtk::Align::Center,
                                connect_clicked => AppMsg::ToggleLanguage,
                            },

                            #[name = "menu_button"]
                            gtk::MenuButton {
                                set_icon_name: "view-more-symbolic",
                                add_css_class: "bt-icon-btn",
                                #[watch]
                                set_tooltip_text: Some(i18n::t(model.config.language).options_tooltip),

                                #[wrap(Some)]
                                set_popover: menu_popover = &gtk::Popover {
                                    add_css_class: "bt-menu-popover",

                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Vertical,
                                        set_spacing: 4,

                                        gtk::Button {
                                            #[watch]
                                            set_label: i18n::t(model.config.language).menu_paired_devices,
                                            set_has_frame: false,
                                            add_css_class: "bt-popover-btn",
                                            connect_clicked[sender, menu_popover] => move |_| {
                                                menu_popover.popdown();
                                                sender.input(AppMsg::Navigate(ActivePage::PairedDevices));
                                            },
                                        },

                                        gtk::Button {
                                            #[watch]
                                            set_label: i18n::t(model.config.language).menu_settings,
                                            set_has_frame: false,
                                            add_css_class: "bt-popover-btn",
                                            connect_clicked[sender, menu_popover] => move |_| {
                                                menu_popover.popdown();
                                                sender.input(AppMsg::Navigate(ActivePage::Settings));
                                            },
                                        },

                                        gtk::Button {
                                            #[watch]
                                            set_label: i18n::t(model.config.language).menu_about,
                                            set_has_frame: false,
                                            add_css_class: "bt-popover-btn",
                                            connect_clicked[sender, menu_popover] => move |_| {
                                                menu_popover.popdown();
                                                sender.input(AppMsg::Navigate(ActivePage::About));
                                            },
                                        },
                                    },
                                },
                            },
                        },

                        // Banner inline de pareamento (Agent1)
                        gtk::Revealer {
                            set_transition_type: gtk::RevealerTransitionType::SlideDown,
                            #[watch]
                            set_reveal_child: model.pairing_prompt.is_some(),

                            gtk::Box {
                                set_orientation: gtk::Orientation::Vertical,
                                set_spacing: 8,
                                add_css_class: "bt-pairing-box",

                                gtk::Label {
                                    #[watch]
                                    set_label: &pairing_title(
                                        model.pairing_prompt.as_ref(),
                                        model.config.language,
                                    ),
                                    set_halign: gtk::Align::Start,
                                    set_wrap: true,
                                    add_css_class: "bt-device-name",
                                },

                                gtk::Label {
                                    #[watch]
                                    set_visible: pairing_code_text(model.pairing_prompt.as_ref()).is_some(),
                                    #[watch]
                                    set_label: &pairing_code_text(model.pairing_prompt.as_ref()).unwrap_or_default(),
                                    set_halign: gtk::Align::Start,
                                    add_css_class: "bt-title",
                                },

                                gtk::Box {
                                    set_orientation: gtk::Orientation::Horizontal,
                                    set_spacing: 6,
                                    #[watch]
                                    set_visible: is_confirmation_prompt(model.pairing_prompt.as_ref()),

                                    gtk::Button {
                                        #[watch]
                                        set_label: confirm_btn_label(
                                            model.pairing_prompt.as_ref(),
                                            model.config.language,
                                        ),
                                        add_css_class: "bt-connect-btn",
                                        connect_clicked => AppMsg::PairingConfirm(true),
                                    },

                                    gtk::Button {
                                        #[watch]
                                        set_label: i18n::t(model.config.language).reject,
                                        add_css_class: "bt-action-btn",
                                        connect_clicked => AppMsg::PairingConfirm(false),
                                    },
                                },

                                gtk::Box {
                                    set_orientation: gtk::Orientation::Horizontal,
                                    set_spacing: 6,
                                    #[watch]
                                    set_visible: is_input_prompt(model.pairing_prompt.as_ref()),

                                    gtk::Entry {
                                        set_hexpand: true,
                                        set_buffer: &model.pairing_entry,
                                        connect_activate => AppMsg::PairingSubmitText,
                                    },

                                    gtk::Button {
                                        #[watch]
                                        set_label: i18n::t(model.config.language).send,
                                        add_css_class: "bt-connect-btn",
                                        connect_clicked => AppMsg::PairingSubmitText,
                                    },

                                    gtk::Button {
                                        #[watch]
                                        set_label: i18n::t(model.config.language).cancel,
                                        add_css_class: "bt-action-btn",
                                        connect_clicked => AppMsg::PairingCancelText,
                                    },
                                },
                            },
                        },

                        // Lista de dispositivos
                        gtk::Label {
                            #[watch]
                            set_visible: model.devices_factory.is_empty(),
                            #[watch]
                            set_label: i18n::t(model.config.language).no_devices_found,
                            set_halign: gtk::Align::Center,
                            set_margin_top: 24,
                            add_css_class: "bt-status",
                        },

                        gtk::ScrolledWindow {
                            set_vexpand: true,
                            set_hscrollbar_policy: gtk::PolicyType::Never,

                            #[local_ref]
                            devices_list -> gtk::ListBox {
                                set_selection_mode: gtk::SelectionMode::None,
                                add_css_class: "bt-list",
                            },
                        },
                    },

                    // ==================== DISPOSITIVOS PAREADOS ====================
                    add_named[Some("paired")] = &gtk::Box {
                        set_orientation: gtk::Orientation::Vertical,
                        #[watch]
                        set_spacing: model.config.spacing,
                        set_margin_all: 14,

                        gtk::Box {
                            set_orientation: gtk::Orientation::Horizontal,
                            set_spacing: 8,

                            gtk::Button {
                                set_icon_name: "go-previous-symbolic",
                                add_css_class: "bt-icon-btn",
                                #[watch]
                                set_tooltip_text: Some(i18n::t(model.config.language).back_tooltip),
                                connect_clicked => AppMsg::Navigate(ActivePage::Main),
                            },

                            gtk::Label {
                                #[watch]
                                set_label: i18n::t(model.config.language).paired_devices_title,
                                set_halign: gtk::Align::Start,
                                set_hexpand: true,
                                add_css_class: "bt-title",
                            },
                        },

                        gtk::Label {
                            #[watch]
                            set_visible: model.paired_factory.is_empty(),
                            #[watch]
                            set_label: i18n::t(model.config.language).no_paired_devices,
                            set_halign: gtk::Align::Center,
                            set_margin_top: 24,
                            add_css_class: "bt-status",
                        },

                        gtk::ScrolledWindow {
                            set_vexpand: true,
                            set_hscrollbar_policy: gtk::PolicyType::Never,

                            #[local_ref]
                            paired_list -> gtk::ListBox {
                                set_selection_mode: gtk::SelectionMode::None,
                                add_css_class: "bt-list",
                            },
                        },
                    },

                    // ==================== PERSONALIZAÇÃO ====================
                    add_named[Some("settings")] = &gtk::Box {
                        set_orientation: gtk::Orientation::Vertical,
                        #[watch]
                        set_spacing: model.config.spacing,
                        set_margin_all: 14,

                        gtk::Box {
                            set_orientation: gtk::Orientation::Horizontal,
                            set_spacing: 8,

                            gtk::Button {
                                set_icon_name: "go-previous-symbolic",
                                add_css_class: "bt-icon-btn",
                                #[watch]
                                set_tooltip_text: Some(i18n::t(model.config.language).back_tooltip),
                                connect_clicked => AppMsg::Navigate(ActivePage::Main),
                            },

                            gtk::Label {
                                #[watch]
                                set_label: i18n::t(model.config.language).settings_title,
                                set_halign: gtk::Align::Start,
                                set_hexpand: true,
                                add_css_class: "bt-title",
                            },

                            gtk::Button {
                                add_css_class: "bt-action-btn",
                                #[watch]
                                set_label: match model.config.language {
                                    Language::Pt => "PT",
                                    Language::En => "EN",
                                },
                                #[watch]
                                set_tooltip_text: Some(i18n::t(model.config.language).language_tooltip),
                                connect_clicked => AppMsg::ToggleLanguage,
                            },
                        },

                        gtk::Label {
                            #[watch]
                            set_visible: model.settings_feedback.is_some(),
                            #[watch]
                            set_label: model.settings_feedback.as_deref().unwrap_or(""),
                            set_halign: gtk::Align::Start,
                            add_css_class: "bt-subtitle",
                        },

                        gtk::ScrolledWindow {
                            set_vexpand: true,
                            set_hscrollbar_policy: gtk::PolicyType::Never,

                            gtk::Box {
                                set_orientation: gtk::Orientation::Vertical,
                                set_spacing: 10,

                                // Seção Bluetooth & Visibilidade
                                gtk::Box {
                                    set_orientation: gtk::Orientation::Vertical,
                                    set_spacing: 6,
                                    add_css_class: "bt-about-card",

                                    gtk::Label {
                                        #[watch]
                                        set_label: i18n::t(model.config.language).bluetooth_section,
                                        set_halign: gtk::Align::Start,
                                        add_css_class: "bt-device-name",
                                    },

                                    // Adaptador (quando > 1)
                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_spacing: 6,
                                        #[watch]
                                        set_visible: model.snapshot.adapters.len() > 1,

                                        gtk::Label {
                                            #[watch]
                                            set_label: i18n::t(model.config.language).adapter_label,
                                            set_hexpand: true,
                                            set_halign: gtk::Align::Start,
                                            add_css_class: "bt-subtitle",
                                        },

                                        gtk::Button {
                                            #[watch]
                                            set_label: model
                                                .snapshot
                                                .adapters
                                                .first()
                                                .map(|a| a.alias.as_str())
                                                .unwrap_or("hci0"),
                                            add_css_class: "bt-action-btn",
                                            connect_clicked => AppMsg::SelectAdapter("hci0".to_string()),
                                        },
                                    },

                                    // Nome do computador (Adapter1::Alias)
                                    gtk::Label {
                                        #[watch]
                                        set_label: i18n::t(model.config.language).adapter_alias_label,
                                        set_halign: gtk::Align::Start,
                                        add_css_class: "bt-subtitle",
                                    },

                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_spacing: 6,

                                        gtk::Entry {
                                            set_hexpand: true,
                                            set_buffer: &model.adapter_alias_buffer,
                                            connect_activate => AppMsg::SaveAdapterAlias,
                                        },

                                        gtk::Button {
                                            #[watch]
                                            set_label: i18n::t(model.config.language).save,
                                            add_css_class: "bt-connect-btn",
                                            connect_clicked => AppMsg::SaveAdapterAlias,
                                        },
                                    },

                                    // Modo de visibilidade (ToggleButtons inline, sem DropDown popup)
                                    gtk::Label {
                                        #[watch]
                                        set_label: i18n::t(model.config.language).visibility_mode_label,
                                        set_halign: gtk::Align::Start,
                                        add_css_class: "bt-subtitle",
                                    },

                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Vertical,
                                        set_spacing: 4,

                                        gtk::Box {
                                            set_orientation: gtk::Orientation::Horizontal,
                                            set_spacing: 6,
                                            set_homogeneous: true,

                                            gtk::ToggleButton {
                                                #[watch]
                                                set_label: i18n::t(model.config.language).vis_while_open,
                                                #[watch]
                                                set_active: model.config.discoverable_mode == DiscoverableMode::WhileOpen,
                                                connect_clicked => AppMsg::SetVisibilityMode(DiscoverableMode::WhileOpen),
                                            },
                                            gtk::ToggleButton {
                                                #[watch]
                                                set_label: i18n::t(model.config.language).vis_always,
                                                #[watch]
                                                set_active: model.config.discoverable_mode == DiscoverableMode::Always,
                                                connect_clicked => AppMsg::SetVisibilityMode(DiscoverableMode::Always),
                                            },
                                        },

                                        gtk::Box {
                                            set_orientation: gtk::Orientation::Horizontal,
                                            set_spacing: 6,
                                            set_homogeneous: true,

                                            gtk::ToggleButton {
                                                #[watch]
                                                set_label: i18n::t(model.config.language).vis_hidden,
                                                #[watch]
                                                set_active: model.config.discoverable_mode == DiscoverableMode::Hidden,
                                                connect_clicked => AppMsg::SetVisibilityMode(DiscoverableMode::Hidden),
                                            },
                                            gtk::ToggleButton {
                                                #[watch]
                                                set_label: i18n::t(model.config.language).vis_temporary,
                                                #[watch]
                                                set_active: model.config.discoverable_mode == DiscoverableMode::Temporary,
                                                connect_clicked => AppMsg::SetVisibilityMode(DiscoverableMode::Temporary),
                                            },
                                        },
                                    },

                                    // Timeout temporário
                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_spacing: 8,
                                        #[watch]
                                        set_visible: model.config.discoverable_mode == DiscoverableMode::Temporary,

                                        gtk::Label {
                                            #[watch]
                                            set_label: i18n::t(model.config.language).temp_timeout_label,
                                            set_hexpand: true,
                                            set_halign: gtk::Align::Start,
                                            add_css_class: "bt-subtitle",
                                        },

                                        gtk::SpinButton {
                                            set_range: (15.0, 600.0),
                                            set_increments: (15.0, 60.0),
                                            set_value: model.config.discoverable_timeout_secs as f64,
                                            connect_realize => |spin| {
                                                disable_scroll_until_focused(spin);
                                            },
                                            connect_value_changed[sender] => move |sb| {
                                                sender.input(AppMsg::SetTempTimeout(sb.value() as u32));
                                            },
                                        },
                                    },

                                    // Auto-trust
                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_spacing: 8,

                                        gtk::Label {
                                            #[watch]
                                            set_label: i18n::t(model.config.language).auto_trust_label,
                                            set_hexpand: true,
                                            set_halign: gtk::Align::Start,
                                            add_css_class: "bt-subtitle",
                                        },

                                        gtk::Switch {
                                            set_active: model.config.auto_trust_on_pair,
                                            connect_state_set[sender] => move |_, state| {
                                                sender.input(AppMsg::SetAutoTrust(state));
                                                gtk::glib::Propagation::Proceed
                                            },
                                        },
                                    },

                                    // Mostrar sem nome
                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_spacing: 8,

                                        gtk::Label {
                                            #[watch]
                                            set_label: i18n::t(model.config.language).show_unnamed_label,
                                            set_hexpand: true,
                                            set_halign: gtk::Align::Start,
                                            add_css_class: "bt-subtitle",
                                        },

                                        gtk::Switch {
                                            set_active: model.config.show_unnamed_devices,
                                            connect_state_set[sender] => move |_, state| {
                                                sender.input(AppMsg::SetShowUnnamed(state));
                                                gtk::glib::Propagation::Proceed
                                            },
                                        },
                                    },

                                    // Auto-scan ao abrir
                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_spacing: 8,

                                        gtk::Label {
                                            #[watch]
                                            set_label: i18n::t(model.config.language).auto_scan_open_label,
                                            set_hexpand: true,
                                            set_halign: gtk::Align::Start,
                                            add_css_class: "bt-subtitle",
                                        },

                                        gtk::Switch {
                                            set_active: model.config.auto_scan_on_open,
                                            connect_state_set[sender] => move |_, state| {
                                                sender.input(AppMsg::SetAutoScanOnOpen(state));
                                                gtk::glib::Propagation::Proceed
                                            },
                                        },
                                    },
                                },

                                // Seção Aparência
                                gtk::Box {
                                    set_orientation: gtk::Orientation::Vertical,
                                    set_spacing: 6,
                                    add_css_class: "bt-about-card",

                                    gtk::Label {
                                        #[watch]
                                        set_label: i18n::t(model.config.language).appearance_section,
                                        set_halign: gtk::Align::Start,
                                        add_css_class: "bt-device-name",
                                    },

                                    gtk::Label {
                                        #[watch]
                                        set_label: i18n::t(model.config.language).theme_presets_label,
                                        set_halign: gtk::Align::Start,
                                        add_css_class: "bt-subtitle",
                                    },

                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_spacing: 6,
                                        set_homogeneous: true,

                                        gtk::Button {
                                            set_label: "Catppuccin",
                                            add_css_class: "bt-action-btn",
                                            connect_clicked => AppMsg::ApplyThemePreset(ThemePreset::Catppuccin),
                                        },
                                        gtk::Button {
                                            set_label: "Tokyo",
                                            add_css_class: "bt-action-btn",
                                            connect_clicked => AppMsg::ApplyThemePreset(ThemePreset::TokyoNight),
                                        },
                                        gtk::Button {
                                            set_label: "Nord",
                                            add_css_class: "bt-action-btn",
                                            connect_clicked => AppMsg::ApplyThemePreset(ThemePreset::Nord),
                                        },
                                        gtk::Button {
                                            set_label: "Gruvbox",
                                            add_css_class: "bt-action-btn",
                                            connect_clicked => AppMsg::ApplyThemePreset(ThemePreset::Gruvbox),
                                        },
                                    },

                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_spacing: 8,

                                        gtk::Label {
                                            #[watch]
                                            set_label: i18n::t(model.config.language).primary_color_label,
                                            set_hexpand: true,
                                            set_halign: gtk::Align::Start,
                                            add_css_class: "bt-subtitle",
                                        },
                                        gtk::ToggleButton {
                                            set_icon_name: "color-select-symbolic",
                                            #[watch]
                                            set_active: model.active_color_target == Some(ColorTarget::Primary),
                                            connect_clicked => AppMsg::ToggleColorPicker(ColorTarget::Primary),
                                        },
                                        gtk::Entry {
                                            set_width_chars: 9,
                                            set_buffer: &model.primary_color_buffer,
                                            connect_changed => AppMsg::ApplyPrimaryColor,
                                        },
                                    },

                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_spacing: 8,

                                        gtk::Label {
                                            #[watch]
                                            set_label: i18n::t(model.config.language).secondary_color_label,
                                            set_hexpand: true,
                                            set_halign: gtk::Align::Start,
                                            add_css_class: "bt-subtitle",
                                        },
                                        gtk::ToggleButton {
                                            set_icon_name: "color-select-symbolic",
                                            #[watch]
                                            set_active: model.active_color_target == Some(ColorTarget::Secondary),
                                            connect_clicked => AppMsg::ToggleColorPicker(ColorTarget::Secondary),
                                        },
                                        gtk::Entry {
                                            set_width_chars: 9,
                                            set_buffer: &model.secondary_color_buffer,
                                            connect_changed => AppMsg::ApplySecondaryColor,
                                        },
                                    },

                                    // Color picker inline (não abre janela separada no Hyprland)
                                    gtk::Revealer {
                                        #[watch]
                                        set_reveal_child: model.active_color_target.is_some(),

                                        gtk::Box {
                                            set_orientation: gtk::Orientation::Vertical,
                                            set_spacing: 4,
                                            add_css_class: "bt-details-box",

                                            #[local_ref]
                                            color_chooser -> gtk::ColorChooserWidget {
                                                set_use_alpha: false,
                                            },
                                        },
                                    },

                                    // Geometria em 2 colunas
                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_spacing: 10,
                                        set_homogeneous: true,

                                        gtk::Box {
                                            set_orientation: gtk::Orientation::Vertical,
                                            set_spacing: 4,

                                            gtk::Label {
                                                #[watch]
                                                set_label: i18n::t(model.config.language).border_radius_label,
                                                set_halign: gtk::Align::Start,
                                                add_css_class: "bt-subtitle",
                                            },
                                            gtk::SpinButton::with_range(0.0, 24.0, 2.0) {
                                                set_value: model.config.border_radius as f64,
                                                connect_realize => |spin| {
                                                    disable_scroll_until_focused(spin);
                                                },
                                                connect_value_changed[sender] => move |sb| {
                                                    sender.input(AppMsg::SetBorderRadius(sb.value_as_int()));
                                                },
                                            },
                                        },

                                        gtk::Box {
                                            set_orientation: gtk::Orientation::Vertical,
                                            set_spacing: 4,

                                            gtk::Label {
                                                #[watch]
                                                set_label: i18n::t(model.config.language).spacing_label,
                                                set_halign: gtk::Align::Start,
                                                add_css_class: "bt-subtitle",
                                            },
                                            gtk::SpinButton::with_range(2.0, 24.0, 2.0) {
                                                set_value: model.config.spacing as f64,
                                                connect_realize => |spin| {
                                                    disable_scroll_until_focused(spin);
                                                },
                                                connect_value_changed[sender] => move |sb| {
                                                    sender.input(AppMsg::SetSpacing(sb.value_as_int()));
                                                },
                                            },
                                        },
                                    },

                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Vertical,
                                        set_spacing: 4,

                                        gtk::Label {
                                            #[watch]
                                            set_label: i18n::t(model.config.language).row_padding_label,
                                            set_halign: gtk::Align::Start,
                                            add_css_class: "bt-subtitle",
                                        },
                                        gtk::SpinButton::with_range(2.0, 20.0, 2.0) {
                                            set_value: model.config.row_padding as f64,
                                            connect_realize => |spin| {
                                                disable_scroll_until_focused(spin);
                                            },
                                            connect_value_changed[sender] => move |sb| {
                                                sender.input(AppMsg::SetRowPadding(sb.value_as_int()));
                                            },
                                        },
                                    },

                                    // Posição (ToggleButtons como no Wi-Fi Menu)
                                    gtk::Label {
                                        #[watch]
                                        set_label: i18n::t(model.config.language).position_label,
                                        set_halign: gtk::Align::Start,
                                        add_css_class: "bt-subtitle",
                                    },

                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_spacing: 6,
                                        set_homogeneous: true,

                                        gtk::ToggleButton {
                                            set_label: "↖",
                                            set_tooltip_text: Some("top-left"),
                                            #[watch]
                                            set_active: model.config.anchor == "top-left",
                                            connect_clicked => AppMsg::SetAnchor("top-left".to_string()),
                                        },
                                        gtk::ToggleButton {
                                            set_label: "↗",
                                            set_tooltip_text: Some("top-right"),
                                            #[watch]
                                            set_active: model.config.anchor == "top-right",
                                            connect_clicked => AppMsg::SetAnchor("top-right".to_string()),
                                        },
                                        gtk::ToggleButton {
                                            set_label: "•",
                                            set_tooltip_text: Some("center"),
                                            #[watch]
                                            set_active: model.config.anchor == "center",
                                            connect_clicked => AppMsg::SetAnchor("center".to_string()),
                                        },
                                        gtk::ToggleButton {
                                            set_label: "↙",
                                            set_tooltip_text: Some("bottom-left"),
                                            #[watch]
                                            set_active: model.config.anchor == "bottom-left",
                                            connect_clicked => AppMsg::SetAnchor("bottom-left".to_string()),
                                        },
                                        gtk::ToggleButton {
                                            set_label: "↘",
                                            set_tooltip_text: Some("bottom-right"),
                                            #[watch]
                                            set_active: model.config.anchor == "bottom-right",
                                            connect_clicked => AppMsg::SetAnchor("bottom-right".to_string()),
                                        },
                                    },

                                    // Margens em 2 colunas
                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_spacing: 10,
                                        set_homogeneous: true,

                                        gtk::Box {
                                            set_orientation: gtk::Orientation::Vertical,
                                            set_spacing: 4,

                                            gtk::Label {
                                                #[watch]
                                                set_label: i18n::t(model.config.language).margin_top_label,
                                                set_halign: gtk::Align::Start,
                                                add_css_class: "bt-subtitle",
                                            },
                                            gtk::SpinButton::with_range(0.0, 120.0, 2.0) {
                                                set_value: model.config.margin_top as f64,
                                                connect_realize => |spin| {
                                                    disable_scroll_until_focused(spin);
                                                },
                                                connect_value_changed[sender] => move |sb| {
                                                    sender.input(AppMsg::SetMarginTop(sb.value_as_int()));
                                                },
                                            },
                                        },

                                        gtk::Box {
                                            set_orientation: gtk::Orientation::Vertical,
                                            set_spacing: 4,

                                            gtk::Label {
                                                #[watch]
                                                set_label: i18n::t(model.config.language).margin_right_label,
                                                set_halign: gtk::Align::Start,
                                                add_css_class: "bt-subtitle",
                                            },
                                            gtk::SpinButton::with_range(0.0, 120.0, 2.0) {
                                                set_value: model.config.margin_right as f64,
                                                connect_realize => |spin| {
                                                    disable_scroll_until_focused(spin);
                                                },
                                                connect_value_changed[sender] => move |sb| {
                                                    sender.input(AppMsg::SetMarginRight(sb.value_as_int()));
                                                },
                                            },
                                        },
                                    },

                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_spacing: 10,
                                        set_homogeneous: true,

                                        gtk::Box {
                                            set_orientation: gtk::Orientation::Vertical,
                                            set_spacing: 4,

                                            gtk::Label {
                                                #[watch]
                                                set_label: i18n::t(model.config.language).margin_bottom_label,
                                                set_halign: gtk::Align::Start,
                                                add_css_class: "bt-subtitle",
                                            },
                                            gtk::SpinButton::with_range(0.0, 120.0, 2.0) {
                                                set_value: model.config.margin_bottom as f64,
                                                connect_realize => |spin| {
                                                    disable_scroll_until_focused(spin);
                                                },
                                                connect_value_changed[sender] => move |sb| {
                                                    sender.input(AppMsg::SetMarginBottom(sb.value_as_int()));
                                                },
                                            },
                                        },

                                        gtk::Box {
                                            set_orientation: gtk::Orientation::Vertical,
                                            set_spacing: 4,

                                            gtk::Label {
                                                #[watch]
                                                set_label: i18n::t(model.config.language).margin_left_label,
                                                set_halign: gtk::Align::Start,
                                                add_css_class: "bt-subtitle",
                                            },
                                            gtk::SpinButton::with_range(0.0, 120.0, 2.0) {
                                                set_value: model.config.margin_left as f64,
                                                connect_realize => |spin| {
                                                    disable_scroll_until_focused(spin);
                                                },
                                                connect_value_changed[sender] => move |sb| {
                                                    sender.input(AppMsg::SetMarginLeft(sb.value_as_int()));
                                                },
                                            },
                                        },
                                    },
                                },

                                // Seção Comportamento
                                gtk::Box {
                                    set_orientation: gtk::Orientation::Vertical,
                                    set_spacing: 6,
                                    add_css_class: "bt-about-card",

                                    gtk::Label {
                                        #[watch]
                                        set_label: i18n::t(model.config.language).behavior_section,
                                        set_halign: gtk::Align::Start,
                                        add_css_class: "bt-device-name",
                                    },

                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_spacing: 8,

                                        gtk::Label {
                                            #[watch]
                                            set_label: i18n::t(model.config.language).close_on_connect_label,
                                            set_hexpand: true,
                                            set_halign: gtk::Align::Start,
                                            add_css_class: "bt-subtitle",
                                        },
                                        gtk::Switch {
                                            set_active: model.config.close_on_connect,
                                            connect_state_set[sender] => move |_, state| {
                                                sender.input(AppMsg::SetCloseOnConnect(state));
                                                gtk::glib::Propagation::Proceed
                                            },
                                        },
                                    },

                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_spacing: 8,

                                        gtk::Label {
                                            #[watch]
                                            set_label: i18n::t(model.config.language).close_on_focus_loss_label,
                                            set_hexpand: true,
                                            set_halign: gtk::Align::Start,
                                            add_css_class: "bt-subtitle",
                                        },
                                        gtk::Switch {
                                            set_active: model.config.close_on_focus_loss,
                                            connect_state_set[sender] => move |_, state| {
                                                sender.input(AppMsg::SetCloseOnFocusLoss(state));
                                                gtk::glib::Propagation::Proceed
                                            },
                                        },
                                    },
                                },

                                // Seção Arquivos
                                gtk::Box {
                                    set_orientation: gtk::Orientation::Vertical,
                                    set_spacing: 6,
                                    add_css_class: "bt-about-card",

                                    gtk::Label {
                                        #[watch]
                                        set_label: i18n::t(model.config.language).files_section,
                                        set_halign: gtk::Align::Start,
                                        add_css_class: "bt-device-name",
                                    },

                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_spacing: 6,

                                        gtk::Button {
                                            #[watch]
                                            set_label: i18n::t(model.config.language).open_config,
                                            set_hexpand: true,
                                            add_css_class: "bt-action-btn",
                                            connect_clicked => AppMsg::OpenConfigFile,
                                        },
                                        gtk::Button {
                                            #[watch]
                                            set_label: i18n::t(model.config.language).open_style,
                                            set_hexpand: true,
                                            add_css_class: "bt-action-btn",
                                            connect_clicked => AppMsg::OpenStyleFile,
                                        },
                                    },

                                    gtk::Button {
                                        #[watch]
                                        set_label: i18n::t(model.config.language).reload_css,
                                        add_css_class: "bt-connect-btn",
                                        connect_clicked => AppMsg::ReloadCss,
                                    },
                                },
                            },
                        },
                    },

                    // ==================== SOBRE ====================
                    add_named[Some("about")] = &gtk::Box {
                        set_orientation: gtk::Orientation::Vertical,
                        set_spacing: 12,
                        set_margin_all: 14,

                        gtk::Box {
                            set_orientation: gtk::Orientation::Horizontal,
                            set_spacing: 8,

                            gtk::Button {
                                set_icon_name: "go-previous-symbolic",
                                add_css_class: "bt-icon-btn",
                                #[watch]
                                set_tooltip_text: Some(i18n::t(model.config.language).back_tooltip),
                                connect_clicked => AppMsg::Navigate(ActivePage::Main),
                            },

                            gtk::Label {
                                #[watch]
                                set_label: i18n::t(model.config.language).about_title,
                                set_halign: gtk::Align::Start,
                                add_css_class: "bt-title",
                            },
                        },

                        gtk::Box {
                            set_orientation: gtk::Orientation::Vertical,
                            set_spacing: 10,
                            set_halign: gtk::Align::Center,
                            set_valign: gtk::Align::Center,
                            set_vexpand: true,
                            add_css_class: "bt-about-card",

                            gtk::Image {
                                set_icon_name: Some("bluetooth-symbolic"),
                                set_pixel_size: 48,
                            },

                            gtk::Label {
                                set_label: env!("CARGO_PKG_NAME"),
                                add_css_class: "bt-title",
                            },

                            gtk::Label {
                                set_label: concat!("v", env!("CARGO_PKG_VERSION")),
                                add_css_class: "bt-subtitle",
                            },

                            gtk::Label {
                                #[watch]
                                set_label: i18n::t(model.config.language).about_description,
                                set_wrap: true,
                                set_justify: gtk::Justification::Center,
                                add_css_class: "bt-status",
                            },

                            gtk::Label {
                                set_label: "Rust • GTK4 • Relm4 • zbus • Hyprland",
                                add_css_class: "bt-subtitle",
                            },

                            gtk::LinkButton {
                                set_uri: REPO_URL,
                                #[watch]
                                set_label: i18n::t(model.config.language).about_github,
                                connect_activate_link => |_| {
                                    if let Err(e) = std::process::Command::new("xdg-open")
                                        .arg(REPO_URL)
                                        .spawn()
                                    {
                                        tracing::warn!("Falha ao abrir link com xdg-open: {e}");
                                    }
                                    gtk::glib::Propagation::Stop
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
        configure_layer_shell(&root, &config);

        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        spawn_backend_worker(config.clone(), cmd_rx, sender.input_sender().clone());

        let devices_factory = FactoryVecDeque::builder()
            .launch(gtk::ListBox::default())
            .forward(sender.input_sender(), AppMsg::DeviceRow);

        let paired_factory = FactoryVecDeque::builder()
            .launch(gtk::ListBox::default())
            .forward(sender.input_sender(), AppMsg::PairedRow);

        let key_controller = gtk::EventControllerKey::new();
        let key_sender = sender.input_sender().clone();
        key_controller.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape {
                let _ = key_sender.send(AppMsg::EscapePressed);
                return gtk::glib::Propagation::Stop;
            }
            gtk::glib::Propagation::Proceed
        });
        root.add_controller(key_controller);

        let close_sender = sender.input_sender().clone();
        root.connect_close_request(move |_| {
            let _ = close_sender.send(AppMsg::CloseRequested);
            gtk::glib::Propagation::Proceed
        });

        let primary_color_buffer = gtk::EntryBuffer::new(Some(&config.primary_color));
        let secondary_color_buffer = gtk::EntryBuffer::new(Some(&config.secondary_color));
        let color_chooser = gtk::ColorChooserWidget::new();
        {
            let sender_clone = sender.clone();
            color_chooser.connect_rgba_notify(move |_| {
                sender_clone.input(AppMsg::ColorPickerChanged);
            });
        }

        let close_on_focus_loss_flag = Rc::new(Cell::new(config.close_on_focus_loss));

        let model = Self {
            config,
            cmd_tx,
            active_page: ActivePage::Main,
            devices_factory,
            paired_factory,
            snapshot: BluetoothSnapshot::default(),
            expanded_path: None,
            expanded_paired_path: None,
            busy: false,
            status_message: None,
            settings_feedback: None,
            pairing_prompt: None,
            pairing_entry: gtk::EntryBuffer::new(None::<&str>),
            adapter_alias_buffer: gtk::EntryBuffer::new(None::<&str>),
            primary_color_buffer,
            secondary_color_buffer,
            active_color_target: None,
            color_chooser: color_chooser.clone(),
            close_on_focus_loss_flag: Rc::clone(&close_on_focus_loss_flag),
        };

        let devices_list = model.devices_factory.widget();
        let paired_list = model.paired_factory.widget();
        let color_chooser = &model.color_chooser;
        let widgets = view_output!();

        let was_active = Cell::new(false);
        let popover_ref = widgets.menu_popover.clone();
        let flag_focus = Rc::clone(&close_on_focus_loss_flag);
        root.connect_is_active_notify(move |win| {
            if win.is_active() {
                was_active.set(true);
            } else if flag_focus.get() && was_active.get() && !popover_ref.is_visible() {
                win.close();
            }
        });

        let win_weak = root.downgrade();
        let flag_popover = Rc::clone(&close_on_focus_loss_flag);
        widgets.menu_popover.connect_closed(move |_| {
            let win_weak = win_weak.clone();
            let flag = Rc::clone(&flag_popover);
            gtk::glib::idle_add_local_once(move || {
                if flag.get()
                    && let Some(win) = win_weak.upgrade()
                    && !win.is_active()
                {
                    win.close();
                }
            });
        });

        ComponentParts { model, widgets }
    }

    fn update(&mut self, msg: Self::Input, _sender: ComponentSender<Self>) {
        match msg {
            AppMsg::Navigate(page) => {
                self.active_page = page;
                self.settings_feedback = None;
                if page == ActivePage::Settings
                    && let Some(adapter) = &self.snapshot.active_adapter
                {
                    self.adapter_alias_buffer.set_text(&adapter.alias);
                }
            }
            AppMsg::SnapshotUpdated(snap) => {
                let first_adapter = self.snapshot.active_adapter.is_none();
                self.snapshot = snap;
                if first_adapter
                    && let Some(adapter) = &self.snapshot.active_adapter
                {
                    self.adapter_alias_buffer.set_text(&adapter.alias);
                }
                self.rebuild_device_lists();
            }
            AppMsg::BackendStatus(status) => {
                self.status_message = status;
            }
            AppMsg::BackendError(err) => {
                self.busy = false;
                self.status_message = Some(err);
                self.sync_row_busy();
            }
            AppMsg::SetBusy(busy) => {
                self.busy = busy;
                self.sync_row_busy();
            }
            AppMsg::ConnectedSuccess => {
                if self.config.close_on_connect {
                    self.shutdown_backend();
                    if let Some(app) = gio::Application::default() {
                        app.quit();
                    }
                }
            }
            AppMsg::AgentPrompt(prompt) => {
                self.pairing_entry.set_text("");
                self.pairing_prompt = prompt;
            }
            AppMsg::PowerSwitchChanged(state) => {
                let currently_powered = adapter_powered(&self.snapshot);
                if state != currently_powered {
                    let s = i18n::t(self.config.language);
                    self.status_message = Some(
                        if state { s.turning_on } else { s.turning_off }.to_string(),
                    );
                    let _ = self.cmd_tx.send(BackendCmd::SetPowered(state));
                }
            }
            AppMsg::ToggleScan => {
                let _ = self.cmd_tx.send(BackendCmd::ToggleDiscovery);
            }
            AppMsg::ToggleVisibility => {
                let _ = self.cmd_tx.send(BackendCmd::ToggleDiscoverable);
            }
            AppMsg::DeviceRow(output) => match output {
                DeviceRowOutput::ToggleExpand(path) => {
                    self.expanded_path = if self.expanded_path.as_deref() == Some(path.as_str()) {
                        None
                    } else {
                        Some(path)
                    };
                    self.sync_row_expansion();
                }
                DeviceRowOutput::Connect(dev) => self.send_connect(dev),
                DeviceRowOutput::Disconnect(dev) => self.send_disconnect(dev),
                DeviceRowOutput::Pair(dev) => {
                    self.busy = true;
                    self.sync_row_busy();
                    let _ = self.cmd_tx.send(BackendCmd::Pair {
                        path: dev.path.as_str().to_string(),
                        auto_trust: self.config.auto_trust_on_pair,
                    });
                }
                DeviceRowOutput::Remove(dev) => self.send_remove(dev),
                DeviceRowOutput::Rename { path, alias } => {
                    let _ = self.cmd_tx.send(BackendCmd::RenameDevice { path, alias });
                }
                DeviceRowOutput::SetTrusted { path, trusted } => {
                    let _ = self.cmd_tx.send(BackendCmd::SetTrusted { path, trusted });
                }
                DeviceRowOutput::SetBlocked { path, blocked } => {
                    let _ = self.cmd_tx.send(BackendCmd::SetBlocked { path, blocked });
                }
                DeviceRowOutput::CopiedFeedback(msg) => {
                    self.status_message = Some(msg);
                }
            },
            AppMsg::PairedRow(output) => match output {
                PairedRowOutput::ToggleExpand(path) => {
                    self.expanded_paired_path =
                        if self.expanded_paired_path.as_deref() == Some(path.as_str()) {
                            None
                        } else {
                            Some(path)
                        };
                    self.sync_paired_expansion();
                }
                PairedRowOutput::Connect(dev) => self.send_connect(dev),
                PairedRowOutput::Disconnect(dev) => self.send_disconnect(dev),
                PairedRowOutput::Remove(dev) => self.send_remove(dev),
                PairedRowOutput::Rename { path, alias } => {
                    let _ = self.cmd_tx.send(BackendCmd::RenameDevice { path, alias });
                }
                PairedRowOutput::SetTrusted { path, trusted } => {
                    let _ = self.cmd_tx.send(BackendCmd::SetTrusted { path, trusted });
                }
                PairedRowOutput::SetBlocked { path, blocked } => {
                    let _ = self.cmd_tx.send(BackendCmd::SetBlocked { path, blocked });
                }
                PairedRowOutput::CopiedFeedback(msg) => {
                    self.status_message = Some(msg);
                }
            },
            AppMsg::PairingConfirm(ok) => {
                self.pairing_prompt = None;
                let _ = self
                    .cmd_tx
                    .send(BackendCmd::RespondPairing(PairingReply::Confirm(ok)));
            }
            AppMsg::PairingSubmitText => {
                let text = self.pairing_entry.text().trim().to_string();
                self.pairing_prompt = None;
                let _ = self
                    .cmd_tx
                    .send(BackendCmd::RespondPairing(PairingReply::Text(if text.is_empty() {
                        None
                    } else {
                        Some(text)
                    })));
            }
            AppMsg::PairingCancelText => {
                self.pairing_prompt = None;
                let _ = self
                    .cmd_tx
                    .send(BackendCmd::RespondPairing(PairingReply::Text(None)));
            }
            AppMsg::SaveAdapterAlias => {
                let alias = self.adapter_alias_buffer.text().trim().to_string();
                if !alias.is_empty() {
                    let _ = self.cmd_tx.send(BackendCmd::SetAdapterAlias(alias));
                }
            }
            AppMsg::SelectAdapter(path) => {
                self.config.preferred_adapter = path.clone();
                self.config.save();
                let _ = self.cmd_tx.send(BackendCmd::SelectAdapter(path));
            }
            AppMsg::SetVisibilityMode(mode) => {
                if mode != self.config.discoverable_mode {
                    self.config.discoverable_mode = mode;
                    self.config.save();
                    let _ = self.cmd_tx.send(BackendCmd::ApplyVisibilityPolicy {
                        mode,
                        timeout_secs: self.config.discoverable_timeout_secs,
                    });
                }
            }
            AppMsg::SetTempTimeout(secs) => {
                if secs != self.config.discoverable_timeout_secs {
                    self.config.discoverable_timeout_secs = secs;
                    self.config.save();
                    if self.config.discoverable_mode == DiscoverableMode::Temporary {
                        let _ = self.cmd_tx.send(BackendCmd::ApplyVisibilityPolicy {
                            mode: DiscoverableMode::Temporary,
                            timeout_secs: secs,
                        });
                    }
                }
            }
            AppMsg::SetAutoTrust(val) => {
                self.config.auto_trust_on_pair = val;
                self.config.save();
            }
            AppMsg::SetShowUnnamed(val) => {
                self.config.show_unnamed_devices = val;
                self.config.save();
                self.rebuild_device_lists();
            }
            AppMsg::SetAutoScanOnOpen(val) => {
                self.config.auto_scan_on_open = val;
                self.config.save();
            }
            AppMsg::ToggleLanguage => {
                self.config.language = match self.config.language {
                    Language::Pt => Language::En,
                    Language::En => Language::Pt,
                };
                self.config.save();
                self.sync_row_language();
            }
            AppMsg::ApplyThemePreset(preset) => {
                let (primary, secondary, bg, text) = match preset {
                    ThemePreset::Catppuccin => ("#89b4fa", "#313244", "#181825", "#cdd6f4"),
                    ThemePreset::TokyoNight => ("#7aa2f7", "#24283b", "#1a1b26", "#c0caf5"),
                    ThemePreset::Nord => ("#88c0d0", "#3b4252", "#2e3440", "#eceff4"),
                    ThemePreset::Gruvbox => ("#fabd2f", "#3c3836", "#282828", "#ebdbb2"),
                };
                self.config.primary_color = primary.to_string();
                self.config.secondary_color = secondary.to_string();
                self.config.bg_color = bg.to_string();
                self.config.text_color = text.to_string();
                self.primary_color_buffer.set_text(primary);
                self.secondary_color_buffer.set_text(secondary);
                self.config.save();
                config::apply_css(&self.config);
            }
            AppMsg::ApplyPrimaryColor => {
                let color = self.primary_color_buffer.text().trim().to_string();
                if !color.is_empty() && color != self.config.primary_color {
                    self.config.primary_color = color;
                    self.config.save();
                    config::apply_css(&self.config);
                }
            }
            AppMsg::ApplySecondaryColor => {
                let color = self.secondary_color_buffer.text().trim().to_string();
                if !color.is_empty() && color != self.config.secondary_color {
                    self.config.secondary_color = color;
                    self.config.save();
                    config::apply_css(&self.config);
                }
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
            AppMsg::ColorPickerChanged => {
                if let Some(target) = self.active_color_target {
                    let rgba = self.color_chooser.rgba();
                    let hex = format!(
                        "#{:02x}{:02x}{:02x}",
                        (rgba.red() * 255.0).round() as u8,
                        (rgba.green() * 255.0).round() as u8,
                        (rgba.blue() * 255.0).round() as u8,
                    );
                    match target {
                        ColorTarget::Primary => {
                            self.config.primary_color = hex.clone();
                            self.primary_color_buffer.set_text(&hex);
                        }
                        ColorTarget::Secondary => {
                            self.config.secondary_color = hex.clone();
                            self.secondary_color_buffer.set_text(&hex);
                        }
                    }
                    self.config.save();
                    config::apply_css(&self.config);
                }
            }
            AppMsg::SetBorderRadius(val) => {
                self.config.border_radius = val;
                self.config.save();
                config::apply_css(&self.config);
            }
            AppMsg::SetSpacing(val) => {
                self.config.spacing = val;
                self.config.save();
                config::apply_css(&self.config);
            }
            AppMsg::SetRowPadding(val) => {
                self.config.row_padding = val;
                self.config.save();
                config::apply_css(&self.config);
            }
            AppMsg::SetAnchor(anchor) => {
                if anchor != self.config.anchor {
                    self.config.anchor = anchor;
                    self.config.save();
                }
            }
            AppMsg::SetMarginTop(v) => {
                self.config.margin_top = v;
                self.config.save();
            }
            AppMsg::SetMarginRight(v) => {
                self.config.margin_right = v;
                self.config.save();
            }
            AppMsg::SetMarginBottom(v) => {
                self.config.margin_bottom = v;
                self.config.save();
            }
            AppMsg::SetMarginLeft(v) => {
                self.config.margin_left = v;
                self.config.save();
            }
            AppMsg::SetCloseOnConnect(v) => {
                self.config.close_on_connect = v;
                self.config.save();
            }
            AppMsg::SetCloseOnFocusLoss(v) => {
                self.config.close_on_focus_loss = v;
                self.close_on_focus_loss_flag.set(v);
                self.config.save();
            }
            AppMsg::OpenConfigFile => {
                if let Some((_, cfg_path, _)) = config::paths() {
                    open_file_in_system(&cfg_path);
                }
            }
            AppMsg::OpenStyleFile => {
                if let Some((_, _, style_path)) = config::paths() {
                    open_file_in_system(&style_path);
                }
            }
            AppMsg::ReloadCss => {
                config::apply_css(&self.config);
                self.settings_feedback =
                    Some(i18n::t(self.config.language).css_reloaded.to_string());
            }
            AppMsg::EscapePressed => {
                if self.active_page != ActivePage::Main {
                    self.active_page = ActivePage::Main;
                    return;
                }
                self.shutdown_backend();
                if let Some(app) = gio::Application::default() {
                    app.quit();
                }
            }
            AppMsg::CloseRequested => {
                self.shutdown_backend();
            }
        }
    }

    fn post_view(&self, widgets: &mut Self::Widgets, _sender: ComponentSender<Self>) {
        let powered = adapter_powered(&self.snapshot);
        if widgets.power_switch.is_active() != powered {
            widgets.power_switch.set_active(powered);
        }

        apply_layer_anchor(&widgets.main_window, &self.config);
    }
}

impl BluetoothApp {
    fn send_connect(&mut self, dev: BluetoothDevice) {
        self.busy = true;
        self.sync_row_busy();
        let _ = self
            .cmd_tx
            .send(BackendCmd::Connect(dev.path.as_str().to_string()));
    }

    fn send_disconnect(&mut self, dev: BluetoothDevice) {
        self.busy = true;
        self.sync_row_busy();
        let _ = self
            .cmd_tx
            .send(BackendCmd::Disconnect(dev.path.as_str().to_string()));
    }

    fn send_remove(&mut self, dev: BluetoothDevice) {
        self.busy = true;
        self.sync_row_busy();
        let _ = self
            .cmd_tx
            .send(BackendCmd::Remove(dev.path.as_str().to_string()));
    }

    fn rebuild_device_lists(&mut self) {
        {
            let mut guard = self.devices_factory.guard();
            guard.clear();

            let show_unnamed = self.config.show_unnamed_devices;
            for dev in &self.snapshot.devices {
                if !show_unnamed && dev.name.is_none() && !dev.paired && !dev.connected {
                    continue;
                }
                let expanded = self.expanded_path.as_deref() == Some(dev.path.as_str());
                guard.push_back(DeviceRowInit {
                    device: dev.clone(),
                    lang: self.config.language,
                    expanded,
                    busy: self.busy,
                });
            }
        }

        {
            let mut guard = self.paired_factory.guard();
            guard.clear();
            for dev in self.snapshot.devices.iter().filter(|d| d.paired) {
                let expanded = self.expanded_paired_path.as_deref() == Some(dev.path.as_str());
                guard.push_back(PairedRowInit {
                    device: dev.clone(),
                    lang: self.config.language,
                    expanded,
                });
            }
        }
    }

    fn sync_row_expansion(&self) {
        for i in 0..self.devices_factory.len() {
            if let Some(row) = self.devices_factory.get(i) {
                let expanded = self.expanded_path.as_deref() == Some(row.device.path.as_str());
                self.devices_factory
                    .send(i, DeviceRowMsg::SetExpanded(expanded));
            }
        }
    }

    fn sync_paired_expansion(&self) {
        for i in 0..self.paired_factory.len() {
            if let Some(row) = self.paired_factory.get(i) {
                let expanded =
                    self.expanded_paired_path.as_deref() == Some(row.device.path.as_str());
                self.paired_factory
                    .send(i, PairedRowMsg::SetExpanded(expanded));
            }
        }
    }

    fn sync_row_busy(&self) {
        for i in 0..self.devices_factory.len() {
            self.devices_factory.send(i, DeviceRowMsg::SetBusy(self.busy));
        }
    }

    fn sync_row_language(&self) {
        for i in 0..self.devices_factory.len() {
            self.devices_factory
                .send(i, DeviceRowMsg::SetLanguage(self.config.language));
        }
        for i in 0..self.paired_factory.len() {
            self.paired_factory
                .send(i, PairedRowMsg::SetLanguage(self.config.language));
        }
    }

    fn shutdown_backend(&self) {
        let (done_tx, done_rx) = std_mpsc::sync_channel(1);
        if self.cmd_tx.send(BackendCmd::Shutdown(done_tx)).is_ok() {
            let _ = done_rx.recv_timeout(Duration::from_millis(500));
        }
    }
}

fn open_file_in_system(path: &std::path::Path) {
    let file = gio::File::for_path(path);
    let launcher = gtk::FileLauncher::new(Some(&file));
    launcher.launch(None::<&gtk::Window>, None::<&gio::Cancellable>, |_| {});
}

fn disable_scroll_until_focused(spin: &gtk::SpinButton) {
    let controllers = spin.observe_controllers();
    let mut scroll_controllers = Vec::new();
    for i in 0..controllers.n_items() {
        if let Some(obj) = controllers.item(i)
            && let Ok(scroll_ctrl) = obj.downcast::<gtk::EventControllerScroll>()
        {
            scroll_ctrl.set_propagation_phase(gtk::PropagationPhase::None);
            scroll_controllers.push(scroll_ctrl);
        }
    }

    if scroll_controllers.is_empty() {
        return;
    }

    let focus_ctrl = gtk::EventControllerFocus::new();
    let enter_ctrls = scroll_controllers.clone();
    focus_ctrl.connect_enter(move |_| {
        for c in &enter_ctrls {
            c.set_propagation_phase(gtk::PropagationPhase::Bubble);
        }
    });
    let leave_ctrls = scroll_controllers;
    focus_ctrl.connect_leave(move |_| {
        for c in &leave_ctrls {
            c.set_propagation_phase(gtk::PropagationPhase::None);
        }
    });
    spin.add_controller(focus_ctrl);
}

fn spawn_backend_worker(
    config: AppConfig,
    mut cmd_rx: mpsc::UnboundedReceiver<BackendCmd>,
    ui_tx: relm4::Sender<AppMsg>,
) {
    thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Runtime::new() else {
            let _ = ui_tx.send(AppMsg::BackendError("Falha ao iniciar runtime tokio".into()));
            return;
        };

        rt.block_on(async move {
            let connection = match dbus::connect_system().await {
                Ok(c) => c,
                Err(e) => {
                    let _ = ui_tx.send(AppMsg::BackendError(format!("D-Bus erro: {e}")));
                    return;
                }
            };

            let preferred = (!config.preferred_adapter.is_empty())
                .then_some(config.preferred_adapter.as_str());
            let manager = match BluetoothManager::new(connection, preferred).await {
                Ok(m) => m,
                Err(e) => {
                    let _ = ui_tx.send(AppMsg::BackendError(format!("BlueZ erro: {e}")));
                    return;
                }
            };

            let (agent_tx, mut agent_rx) = mpsc::unbounded_channel();
            if let Err(e) = register_agent(manager.connection(), agent_tx).await {
                tracing::warn!("Não foi possível registrar Agent1: {e}");
            }

            let mut current_vis_mode = config.discoverable_mode;
            apply_visibility_policy(&manager, current_vis_mode, config.discoverable_timeout_secs)
                .await;

            let mut started_discovery = false;
            if config.auto_scan_on_open && manager.start_discovery().await.is_ok() {
                started_discovery = true;
            }

            if let Ok(snap) = manager.snapshot().await {
                let _ = ui_tx.send(AppMsg::SnapshotUpdated(snap));
            }

            let om = manager.object_manager();
            let mut added = om.receive_interfaces_added().await.ok();
            let mut removed = om.receive_interfaces_removed().await.ok();

            let rule = MatchRule::builder()
                .msg_type(zbus::MessageType::Signal)
                .sender("org.bluez")
                .and_then(|r| r.interface("org.freedesktop.DBus.Properties"))
                .and_then(|r| r.member("PropertiesChanged"))
                .map(|r| r.build());
            let mut props_stream = match rule {
                Ok(r) => zbus::MessageStream::for_match_rule(r, manager.connection(), None)
                    .await
                    .ok(),
                Err(_) => None,
            };

            let mut pending_agent: Option<PendingResponder> = None;

            loop {
                tokio::select! {
                    Some(cmd) = cmd_rx.recv() => {
                        match cmd {
                            BackendCmd::Shutdown(done_tx) => {
                                if started_discovery {
                                    let _ = manager.stop_discovery().await;
                                }
                                if current_vis_mode == DiscoverableMode::WhileOpen {
                                    let _ = manager.set_discoverable(false, None).await;
                                }
                                let _ = unregister_agent(manager.connection()).await;
                                let _ = done_tx.send(());
                                break;
                            }
                            BackendCmd::RespondPairing(reply) => {
                                if let Some(resp) = pending_agent.take() {
                                    let auto_trust_path =
                                        deliver_pairing_reply(resp, reply, config.auto_trust_on_pair);
                                    if let Some(dev_path) = auto_trust_path {
                                        let mgr = manager.clone();
                                        tokio::spawn(async move {
                                            if let Ok(p) = ObjectPath::try_from(dev_path.as_str()) {
                                                let _ = mgr.set_trusted(p, true).await;
                                            }
                                        });
                                    }
                                }
                            }
                            BackendCmd::ApplyVisibilityPolicy { mode, timeout_secs } => {
                                current_vis_mode = mode;
                                apply_visibility_policy(&manager, mode, timeout_secs).await;
                            }
                            BackendCmd::SelectAdapter(path) => {
                                let _ = manager.select_initial_adapter(Some(&path)).await;
                            }
                            other => {
                                handle_backend_cmd(
                                    &manager,
                                    other,
                                    &mut started_discovery,
                                    &config,
                                    &ui_tx,
                                )
                                .await;
                            }
                        }
                        if let Ok(snap) = manager.snapshot().await {
                            let _ = ui_tx.send(AppMsg::SnapshotUpdated(snap));
                        }
                    }
                    Some(event) = agent_rx.recv() => {
                        let devices = manager
                            .snapshot()
                            .await
                            .map(|s| s.devices)
                            .unwrap_or_default();
                        handle_agent_event(
                            event,
                            &devices,
                            config.auto_trust_on_pair,
                            &mut pending_agent,
                            &ui_tx,
                        );
                    }
                    Some(_) = next_stream_opt(&mut added) => {
                        if let Ok(snap) = manager.snapshot().await {
                            let _ = ui_tx.send(AppMsg::SnapshotUpdated(snap));
                        }
                    }
                    Some(_) = next_stream_opt(&mut removed) => {
                        if let Ok(snap) = manager.snapshot().await {
                            let _ = ui_tx.send(AppMsg::SnapshotUpdated(snap));
                        }
                    }
                    Some(_) = next_stream_opt(&mut props_stream) => {
                        if let Ok(snap) = manager.snapshot().await {
                            let _ = ui_tx.send(AppMsg::SnapshotUpdated(snap));
                        }
                    }
                }
            }
        });
    });
}

async fn apply_visibility_policy(
    manager: &BluetoothManager,
    mode: DiscoverableMode,
    timeout_secs: u32,
) {
    match mode {
        DiscoverableMode::WhileOpen | DiscoverableMode::Always => {
            let _ = manager.set_discoverable(true, Some(0)).await;
        }
        DiscoverableMode::Hidden => {
            let _ = manager.set_discoverable(false, None).await;
        }
        DiscoverableMode::Temporary => {
            let _ = manager.set_discoverable(true, Some(timeout_secs)).await;
        }
    }
}

enum PendingResponder {
    Confirm {
        tx: oneshot::Sender<Result<(), AgentError>>,
        auto_trust_path: Option<String>,
    },
    Pin(oneshot::Sender<Result<String, AgentError>>),
    Passkey(oneshot::Sender<Result<u32, AgentError>>),
}

fn deliver_pairing_reply(
    pending: PendingResponder,
    reply: PairingReply,
    auto_trust: bool,
) -> Option<String> {
    match (pending, reply) {
        (
            PendingResponder::Confirm {
                tx,
                auto_trust_path,
            },
            PairingReply::Confirm(true),
        ) => {
            let _ = tx.send(Ok(()));
            if auto_trust {
                auto_trust_path
            } else {
                None
            }
        }
        (PendingResponder::Confirm { tx, .. }, _) => {
            let _ = tx.send(Err(AgentError::Rejected("Rejeitado".into())));
            None
        }
        (PendingResponder::Pin(tx), PairingReply::Text(Some(pin))) => {
            let _ = tx.send(Ok(pin));
            None
        }
        (PendingResponder::Pin(tx), _) => {
            let _ = tx.send(Err(AgentError::Canceled("Cancelado".into())));
            None
        }
        (PendingResponder::Passkey(tx), PairingReply::Text(Some(raw))) => {
            let res = raw
                .parse::<u32>()
                .map_err(|_| AgentError::Rejected("Passkey inválida".into()));
            let _ = tx.send(res);
            None
        }
        (PendingResponder::Passkey(tx), _) => {
            let _ = tx.send(Err(AgentError::Canceled("Cancelado".into())));
            None
        }
    }
}

fn handle_agent_event(
    event: AgentEvent,
    devices: &[BluetoothDevice],
    auto_trust: bool,
    pending: &mut Option<PendingResponder>,
    ui_tx: &relm4::Sender<AppMsg>,
) {
    let find_dev = |path: &str| devices.iter().find(|d| d.path.as_str() == path);
    let label_for = |path: &str| -> String {
        find_dev(path)
            .map(|d| d.alias.clone())
            .unwrap_or_else(|| path.to_string())
    };

    match event {
        AgentEvent::RequestConfirmation {
            device,
            passkey,
            responder,
        } => {
            *pending = Some(PendingResponder::Confirm {
                tx: responder,
                auto_trust_path: Some(device.as_str().to_string()),
            });
            let _ = ui_tx.send(AppMsg::AgentPrompt(Some(PairingPrompt::ConfirmPasskey {
                device_label: label_for(device.as_str()),
                passkey,
            })));
        }
        AgentEvent::RequestPinCode { device, responder } => {
            *pending = Some(PendingResponder::Pin(responder));
            let _ = ui_tx.send(AppMsg::AgentPrompt(Some(PairingPrompt::EnterPin {
                device_label: label_for(device.as_str()),
            })));
        }
        AgentEvent::RequestPasskey { device, responder } => {
            *pending = Some(PendingResponder::Passkey(responder));
            let _ = ui_tx.send(AppMsg::AgentPrompt(Some(PairingPrompt::EnterPasskey {
                device_label: label_for(device.as_str()),
            })));
        }
        AgentEvent::DisplayPinCode { device, pincode } => {
            let _ = ui_tx.send(AppMsg::AgentPrompt(Some(PairingPrompt::DisplayPin {
                device_label: label_for(device.as_str()),
                pincode,
            })));
        }
        AgentEvent::DisplayPasskey {
            device,
            passkey,
            entered,
        } => {
            let _ = ui_tx.send(AppMsg::AgentPrompt(Some(PairingPrompt::DisplayPasskey {
                device_label: label_for(device.as_str()),
                passkey,
                entered,
            })));
        }
        AgentEvent::RequestAuthorization { device, responder } => {
            *pending = Some(PendingResponder::Confirm {
                tx: responder,
                auto_trust_path: Some(device.as_str().to_string()),
            });
            let _ = ui_tx.send(AppMsg::AgentPrompt(Some(PairingPrompt::Authorize {
                device_label: label_for(device.as_str()),
                detail: None,
            })));
        }
        AgentEvent::AuthorizeService {
            device,
            uuid,
            responder,
        } => {
            // Se o dispositivo já é confiável (ou pareado com auto_trust), autoriza automaticamente.
            if let Some(dev) = find_dev(device.as_str())
                && (dev.trusted || (auto_trust && dev.paired))
            {
                let _ = responder.send(Ok(()));
                return;
            }
            *pending = Some(PendingResponder::Confirm {
                tx: responder,
                auto_trust_path: None,
            });
            let _ = ui_tx.send(AppMsg::AgentPrompt(Some(PairingPrompt::Authorize {
                device_label: label_for(device.as_str()),
                detail: Some(friendly_service_name(&uuid)),
            })));
        }
        AgentEvent::Cancel | AgentEvent::Release => {
            *pending = None;
            let _ = ui_tx.send(AppMsg::AgentPrompt(None));
        }
    }
}

fn friendly_service_name(uuid: &str) -> String {
    let lower = uuid.to_lowercase();
    if lower.starts_with("0000110a")
        || lower.starts_with("0000110b")
        || lower.starts_with("0000110d")
    {
        "Áudio Bluetooth (A2DP)".to_string()
    } else if lower.starts_with("0000111e") || lower.starts_with("00001108") {
        "Chamadas / Viva-voz (HFP)".to_string()
    } else if lower.starts_with("0000110c") || lower.starts_with("0000110e") {
        "Controle de mídia (AVRCP)".to_string()
    } else if lower.starts_with("0000112f") || lower.starts_with("00001130") {
        "Agenda telefônica (PBAP)".to_string()
    } else if lower.starts_with("00001115") || lower.starts_with("00001116") {
        "Rede / Tethering (PAN)".to_string()
    } else if lower.starts_with("00001105") || lower.starts_with("00001106") {
        "Transferência de arquivos (OBEX)".to_string()
    } else if lower.starts_with("00001132") {
        "Mensagens (MAP)".to_string()
    } else if lower.starts_with("00001124") || lower.starts_with("00001812") {
        "Teclado / Mouse (HID)".to_string()
    } else {
        uuid.to_string()
    }
}

async fn handle_backend_cmd(
    manager: &BluetoothManager,
    cmd: BackendCmd,
    started_discovery: &mut bool,
    config: &AppConfig,
    ui_tx: &relm4::Sender<AppMsg>,
) {
    let res: zbus::Result<()> = match cmd {
        BackendCmd::SetPowered(powered) => manager.set_powered(powered).await,
        BackendCmd::ToggleDiscovery => {
            let is_discovering = manager
                .snapshot()
                .await
                .ok()
                .and_then(|s| s.active_adapter)
                .is_some_and(|a| a.discovering);
            if is_discovering {
                *started_discovery = false;
                manager.stop_discovery().await
            } else {
                *started_discovery = true;
                manager.start_discovery().await
            }
        }
        BackendCmd::ToggleDiscoverable => {
            let is_disc = manager
                .snapshot()
                .await
                .ok()
                .and_then(|s| s.active_adapter)
                .is_some_and(|a| a.discoverable);
            let timeout = if is_disc {
                None
            } else if config.discoverable_mode == DiscoverableMode::Temporary {
                Some(config.discoverable_timeout_secs)
            } else {
                Some(0)
            };
            manager.set_discoverable(!is_disc, timeout).await
        }
        BackendCmd::SetAdapterAlias(alias) => manager.set_adapter_alias(&alias).await,
        BackendCmd::Connect(path) => {
            if *started_discovery {
                let _ = manager.stop_discovery().await;
                *started_discovery = false;
            }
            spawn_device_op(manager, ui_tx, true, move |mgr| async move {
                let p = ObjectPath::try_from(path.as_str()).map_err(zbus::Error::Variant)?;
                mgr.connect_device(p).await
            });
            Ok(())
        }
        BackendCmd::Disconnect(path) => {
            spawn_device_op(manager, ui_tx, false, move |mgr| async move {
                let p = ObjectPath::try_from(path.as_str()).map_err(zbus::Error::Variant)?;
                mgr.disconnect_device(p).await
            });
            Ok(())
        }
        BackendCmd::Pair { path, auto_trust } => {
            if *started_discovery {
                let _ = manager.stop_discovery().await;
                *started_discovery = false;
            }
            // Executa em task separada para não bloquear o `tokio::select!` durante o Agent1.
            spawn_device_op(manager, ui_tx, false, move |mgr| async move {
                let p = ObjectPath::try_from(path.as_str()).map_err(zbus::Error::Variant)?;
                mgr.pair_device(p, auto_trust).await
            });
            Ok(())
        }
        BackendCmd::Remove(path) => {
            spawn_device_op(manager, ui_tx, false, move |mgr| async move {
                let p = ObjectPath::try_from(path.as_str()).map_err(zbus::Error::Variant)?;
                mgr.remove_device(p).await
            });
            Ok(())
        }
        BackendCmd::RenameDevice { path, alias } => match ObjectPath::try_from(path.as_str()) {
            Ok(p) => manager.set_device_alias(p, &alias).await,
            Err(e) => Err(zbus::Error::Variant(e)),
        },
        BackendCmd::SetTrusted { path, trusted } => match ObjectPath::try_from(path.as_str()) {
            Ok(p) => manager.set_trusted(p, trusted).await,
            Err(e) => Err(zbus::Error::Variant(e)),
        },
        BackendCmd::SetBlocked { path, blocked } => match ObjectPath::try_from(path.as_str()) {
            Ok(p) => manager.set_blocked(p, blocked).await,
            Err(e) => Err(zbus::Error::Variant(e)),
        },
        BackendCmd::ApplyVisibilityPolicy { .. }
        | BackendCmd::SelectAdapter(_)
        | BackendCmd::RespondPairing(_)
        | BackendCmd::Shutdown(_) => Ok(()),
    };

    if let Err(e) = res {
        let _ = ui_tx.send(AppMsg::BackendError(friendly_bluez_error(&e)));
    } else {
        let _ = ui_tx.send(AppMsg::BackendStatus(None));
    }
}

fn spawn_device_op<F, Fut>(
    manager: &BluetoothManager,
    ui_tx: &relm4::Sender<AppMsg>,
    notify_connected: bool,
    op: F,
) where
    F: FnOnce(BluetoothManager) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = zbus::Result<()>> + Send,
{
    let mgr = manager.clone();
    let ui = ui_tx.clone();
    tokio::spawn(async move {
        let res = op(mgr.clone()).await;
        let _ = ui.send(AppMsg::SetBusy(false));
        match res {
            Ok(()) => {
                let _ = ui.send(AppMsg::BackendStatus(None));
                if notify_connected {
                    let _ = ui.send(AppMsg::ConnectedSuccess);
                }
            }
            Err(e) => {
                let _ = ui.send(AppMsg::BackendError(friendly_bluez_error(&e)));
            }
        }
        if let Ok(snap) = mgr.snapshot().await {
            let _ = ui.send(AppMsg::SnapshotUpdated(snap));
        }
    });
}

async fn next_stream_opt<S: StreamExt + Unpin>(stream: &mut Option<S>) -> Option<S::Item> {
    match stream {
        Some(s) => s.next().await,
        None => std::future::pending().await,
    }
}

fn friendly_bluez_error(err: &zbus::Error) -> String {
    let raw = err.to_string();
    if raw.contains("br-connection-page-timeout") || raw.contains("Timed out") {
        "Tempo esgotado — verifique se o dispositivo está ligado e próximo".to_string()
    } else if raw.contains("br-connection-profile-unavailable") {
        "Perfil de conexão indisponível no dispositivo".to_string()
    } else if raw.contains("AuthenticationFailed") {
        "Falha de autenticação / PIN incorreto".to_string()
    } else if raw.contains("InProgress") {
        "Operação já em andamento, aguarde...".to_string()
    } else if raw.contains("Blocked") || raw.contains("rfkill") {
        "Adaptador bloqueado (rfkill)".to_string()
    } else {
        raw
    }
}

fn adapter_powered(snap: &BluetoothSnapshot) -> bool {
    snap.active_adapter.as_ref().is_some_and(|a| a.powered)
}

fn adapter_discovering(snap: &BluetoothSnapshot) -> bool {
    snap.active_adapter.as_ref().is_some_and(|a| a.discovering)
}

fn adapter_discoverable(snap: &BluetoothSnapshot) -> bool {
    snap.active_adapter.as_ref().is_some_and(|a| a.discoverable)
}

fn header_status_text(
    snap: &BluetoothSnapshot,
    override_msg: Option<&str>,
    lang: Language,
) -> String {
    if let Some(msg) = override_msg {
        return msg.to_string();
    }
    let s = i18n::t(lang);
    let Some(adapter): Option<&AdapterInfo> = snap.active_adapter.as_ref() else {
        return s.no_adapter.to_string();
    };
    if !adapter.powered {
        return s.bluetooth_off.to_string();
    }
    let vis = if adapter.discoverable {
        s.vis_active_badge
    } else {
        s.vis_hidden_badge
    };
    if adapter.discovering {
        format!("{} • {vis}", s.scanning)
    } else {
        format!("{} • {vis}", adapter.address)
    }
}

fn pairing_title(prompt: Option<&PairingPrompt>, lang: Language) -> String {
    let s = i18n::t(lang);
    match prompt {
        Some(PairingPrompt::ConfirmPasskey { device_label, .. }) => {
            format!("{}: {device_label}", s.pairing_confirm_code)
        }
        Some(PairingPrompt::EnterPin { device_label }) => {
            format!("{}: {device_label}", s.pairing_enter_pin)
        }
        Some(PairingPrompt::EnterPasskey { device_label }) => {
            format!("{}: {device_label}", s.pairing_enter_passkey)
        }
        Some(PairingPrompt::DisplayPin { device_label, .. }) => {
            format!("{}: {device_label}", s.pairing_display_pin)
        }
        Some(PairingPrompt::DisplayPasskey { device_label, .. }) => {
            format!("{}: {device_label}", s.pairing_display_passkey)
        }
        Some(PairingPrompt::Authorize {
            device_label,
            detail,
        }) => match detail {
            Some(uuid) => format!("{} ({device_label} • {uuid})", s.pairing_authorize),
            None => format!("{} ({device_label})", s.pairing_authorize),
        },
        None => String::new(),
    }
}

fn pairing_code_text(prompt: Option<&PairingPrompt>) -> Option<String> {
    match prompt {
        Some(PairingPrompt::ConfirmPasskey { passkey, .. }) => Some(format!("{passkey:06}")),
        Some(PairingPrompt::DisplayPin { pincode, .. }) => Some(pincode.clone()),
        Some(PairingPrompt::DisplayPasskey {
            passkey, entered, ..
        }) => Some(format!("{passkey:06} ({entered})")),
        _ => None,
    }
}

fn is_confirmation_prompt(prompt: Option<&PairingPrompt>) -> bool {
    matches!(
        prompt,
        Some(PairingPrompt::ConfirmPasskey { .. } | PairingPrompt::Authorize { .. })
    )
}

fn is_input_prompt(prompt: Option<&PairingPrompt>) -> bool {
    matches!(
        prompt,
        Some(PairingPrompt::EnterPin { .. } | PairingPrompt::EnterPasskey { .. })
    )
}

fn confirm_btn_label(prompt: Option<&PairingPrompt>, lang: Language) -> &'static str {
    let s = i18n::t(lang);
    match prompt {
        Some(PairingPrompt::Authorize { .. }) => s.authorize,
        _ => s.confirm,
    }
}

pub fn apply_layer_anchor(window: &gtk::Window, config: &AppConfig) {
    let anchor = config.anchor.as_str();
    let top = anchor.contains("top");
    let bottom = anchor.contains("bottom");
    let left = anchor.contains("left");
    let right = anchor.contains("right");

    window.set_anchor(Edge::Top, top);
    window.set_anchor(Edge::Bottom, bottom);
    window.set_anchor(Edge::Left, left);
    window.set_anchor(Edge::Right, right);

    window.set_margin(Edge::Top, config.margin_top);
    window.set_margin(Edge::Right, config.margin_right);
    window.set_margin(Edge::Bottom, config.margin_bottom);
    window.set_margin(Edge::Left, config.margin_left);
}

fn configure_layer_shell(window: &gtk::Window, config: &AppConfig) {
    if !gtk4_layer_shell::is_supported() {
        tracing::warn!("gtk4-layer-shell não suportado neste compositor; abrindo como janela padrão");
        return;
    }

    window.init_layer_shell();
    window.set_layer(Layer::Overlay);
    window.set_keyboard_mode(KeyboardMode::OnDemand);
    window.set_namespace(Some("just-bluetooth-menu"));
    apply_layer_anchor(window, config);
}

pub fn run_gui(config: AppConfig) {
    let app = RelmApp::new("com.github.thaylorhugo.JustBluetoothMenu");
    app.with_args(vec!["just-bluetooth-menu".to_string()])
        .run::<BluetoothApp>(config);
}
