use relm4::gtk;
use relm4::gtk::gdk;
use relm4::gtk::prelude::*;
use relm4::prelude::*;

use crate::dbus::bluetooth::BluetoothDevice;
use crate::i18n::{self, Language};

#[derive(Debug, Clone)]
pub struct DeviceRowInit {
    pub device: BluetoothDevice,
    pub lang: Language,
    pub expanded: bool,
    pub busy: bool,
}

#[derive(Debug, Clone)]
pub struct DeviceRow {
    pub device: BluetoothDevice,
    pub lang: Language,
    pub expanded: bool,
    pub busy: bool,
    pub renaming: bool,
    pub rename_buffer: gtk::EntryBuffer,
}

#[derive(Debug)]
pub enum DeviceRowMsg {
    ToggleExpandClicked,
    SetExpanded(bool),
    #[allow(dead_code)]
    SetLanguage(Language),
    SetBusy(bool),
    PrimaryActionClicked,
    ForgetClicked,
    CopyMacClicked,
    StartRename,
    CancelRename,
    SubmitRename,
    ToggleTrusted(bool),
    ToggleBlocked(bool),
}

#[derive(Debug)]
pub enum DeviceRowOutput {
    ToggleExpand(String),
    Connect(BluetoothDevice),
    Disconnect(BluetoothDevice),
    Pair(BluetoothDevice),
    Remove(BluetoothDevice),
    Rename { path: String, alias: String },
    SetTrusted { path: String, trusted: bool },
    SetBlocked { path: String, blocked: bool },
    CopiedFeedback(String),
}

#[relm4::factory(pub)]
impl FactoryComponent for DeviceRow {
    type Init = DeviceRowInit;
    type Input = DeviceRowMsg;
    type Output = DeviceRowOutput;
    type CommandOutput = ();
    type ParentWidget = gtk::ListBox;

    view! {
        gtk::Box {
            set_orientation: gtk::Orientation::Vertical,
            set_spacing: 4,
            add_css_class: "bt-row",
            #[watch]
            set_css_classes: if self.device.connected {
                &["bt-row", "bt-row-connected"]
            } else {
                &["bt-row"]
            },

            gtk::Box {
                set_orientation: gtk::Orientation::Horizontal,
                set_spacing: 6,

                gtk::Button {
                    set_has_frame: false,
                    set_hexpand: true,
                    add_css_class: "bt-row-expand-btn",
                    connect_clicked => DeviceRowMsg::ToggleExpandClicked,

                    gtk::Box {
                        set_orientation: gtk::Orientation::Horizontal,
                        set_spacing: 8,

                        gtk::Image {
                            #[watch]
                            set_icon_name: Some(if self.expanded {
                                "pan-down-symbolic"
                            } else {
                                "pan-end-symbolic"
                            }),
                        },

                        gtk::Image {
                            add_css_class: "bt-device-icon",
                            set_icon_name: Some(device_icon_name(&self.device)),
                        },

                        gtk::Box {
                            set_orientation: gtk::Orientation::Vertical,
                            set_hexpand: true,
                            set_spacing: 2,

                            gtk::Label {
                                #[watch]
                                set_label: &self.device.alias,
                                set_halign: gtk::Align::Start,
                                set_ellipsize: gtk::pango::EllipsizeMode::End,
                                add_css_class: "bt-device-name",
                            },

                            gtk::Label {
                                #[watch]
                                set_label: &format_subtitle(&self.device, self.lang),
                                set_halign: gtk::Align::Start,
                                set_ellipsize: gtk::pango::EllipsizeMode::End,
                                add_css_class: "bt-subtitle",
                            },
                        },

                        gtk::Label {
                            add_css_class: "bt-badge",
                            #[watch]
                            set_visible: self.device.battery.is_some(),
                            #[watch]
                            set_label: &self.device.battery.map(|b| format!("{b}%")).unwrap_or_default(),
                        },
                    },
                },

                gtk::Button {
                    add_css_class: "bt-action-btn",
                    #[watch]
                    set_css_classes: if self.device.connected {
                        &["bt-action-btn"]
                    } else {
                        &["bt-connect-btn"]
                    },
                    set_valign: gtk::Align::Center,
                    set_margin_end: 8,
                    #[watch]
                    set_sensitive: !self.busy,
                    #[watch]
                    set_label: primary_action_label(&self.device, self.lang),
                    connect_clicked => DeviceRowMsg::PrimaryActionClicked,
                },
            },

            gtk::Revealer {
                set_transition_type: gtk::RevealerTransitionType::SlideDown,
                #[watch]
                set_reveal_child: self.expanded,

                gtk::Box {
                    set_orientation: gtk::Orientation::Vertical,
                    set_spacing: 6,
                    add_css_class: "bt-details-box",

                    // MAC + Copiar
                    gtk::Box {
                        set_orientation: gtk::Orientation::Horizontal,
                        set_spacing: 6,

                        gtk::Label {
                            #[watch]
                            set_label: &format!("{}: {}", i18n::t(self.lang).mac_address, self.device.address),
                            set_halign: gtk::Align::Start,
                            set_hexpand: true,
                            add_css_class: "bt-subtitle",
                        },

                        gtk::Button {
                            set_icon_name: "edit-copy-symbolic",
                            add_css_class: "bt-icon-btn",
                            #[watch]
                            set_tooltip_text: Some(i18n::t(self.lang).copy_mac_tooltip),
                            connect_clicked => DeviceRowMsg::CopyMacClicked,
                        },
                    },

                    // Bateria / RSSI / Perfis
                    gtk::Label {
                        #[watch]
                        set_visible: self.device.battery.is_some() || self.device.rssi.is_some(),
                        #[watch]
                        set_label: &format_metrics(&self.device, self.lang),
                        set_halign: gtk::Align::Start,
                        add_css_class: "bt-subtitle",
                    },

                    gtk::Label {
                        #[watch]
                        set_visible: !self.device.uuids.is_empty(),
                        #[watch]
                        set_label: &format_profiles(&self.device.uuids, self.lang),
                        set_halign: gtk::Align::Start,
                        set_wrap: true,
                        add_css_class: "bt-subtitle",
                    },

                    // Renomear (para dispositivos pareados)
                    gtk::Box {
                        set_orientation: gtk::Orientation::Horizontal,
                        set_spacing: 6,
                        #[watch]
                        set_visible: self.device.paired && self.renaming,

                        gtk::Entry {
                            set_hexpand: true,
                            set_buffer: &self.rename_buffer,
                            #[watch]
                            set_placeholder_text: Some(i18n::t(self.lang).rename_placeholder),
                            connect_activate => DeviceRowMsg::SubmitRename,
                        },

                        gtk::Button {
                            #[watch]
                            set_label: i18n::t(self.lang).save,
                            add_css_class: "bt-connect-btn",
                            connect_clicked => DeviceRowMsg::SubmitRename,
                        },

                        gtk::Button {
                            #[watch]
                            set_label: i18n::t(self.lang).cancel,
                            add_css_class: "bt-action-btn",
                            connect_clicked => DeviceRowMsg::CancelRename,
                        },
                    },

                    // Switches Trusted / Blocked (para pareados)
                    gtk::Box {
                        set_orientation: gtk::Orientation::Horizontal,
                        set_spacing: 8,
                        #[watch]
                        set_visible: self.device.paired,

                        gtk::Label {
                            #[watch]
                            set_label: i18n::t(self.lang).trusted,
                            set_halign: gtk::Align::Start,
                            set_hexpand: true,
                            add_css_class: "bt-subtitle",
                        },

                        gtk::Switch {
                            #[watch]
                            set_active: self.device.trusted,
                            connect_state_set[sender] => move |_, state| {
                                sender.input(DeviceRowMsg::ToggleTrusted(state));
                                gtk::glib::Propagation::Proceed
                            },
                        },
                    },

                    gtk::Box {
                        set_orientation: gtk::Orientation::Horizontal,
                        set_spacing: 8,
                        #[watch]
                        set_visible: self.device.paired,

                        gtk::Label {
                            #[watch]
                            set_label: i18n::t(self.lang).blocked,
                            set_halign: gtk::Align::Start,
                            set_hexpand: true,
                            add_css_class: "bt-subtitle",
                        },

                        gtk::Switch {
                            #[watch]
                            set_active: self.device.blocked,
                            connect_state_set[sender] => move |_, state| {
                                sender.input(DeviceRowMsg::ToggleBlocked(state));
                                gtk::glib::Propagation::Proceed
                            },
                        },
                    },

                    // Ações secundárias (Renomear, Esquecer)
                    gtk::Box {
                        set_orientation: gtk::Orientation::Horizontal,
                        set_spacing: 6,
                        #[watch]
                        set_visible: self.device.paired,

                        gtk::Button {
                            #[watch]
                            set_label: i18n::t(self.lang).rename,
                            add_css_class: "bt-action-btn",
                            #[watch]
                            set_visible: !self.renaming,
                            connect_clicked => DeviceRowMsg::StartRename,
                        },

                        gtk::Box {
                            set_hexpand: true,
                        },

                        gtk::Button {
                            #[watch]
                            set_label: i18n::t(self.lang).forget,
                            add_css_class: "bt-forget-btn",
                            #[watch]
                            set_sensitive: !self.busy,
                            connect_clicked => DeviceRowMsg::ForgetClicked,
                        },
                    },
                },
            },
        }
    }

    fn init_model(init: Self::Init, _index: &DynamicIndex, _sender: FactorySender<Self>) -> Self {
        let rename_buffer = gtk::EntryBuffer::new(Some(&init.device.alias));
        Self {
            device: init.device,
            lang: init.lang,
            expanded: init.expanded,
            busy: init.busy,
            renaming: false,
            rename_buffer,
        }
    }

    fn update(&mut self, msg: Self::Input, sender: FactorySender<Self>) {
        match msg {
            DeviceRowMsg::ToggleExpandClicked => {
                let _ = sender.output(DeviceRowOutput::ToggleExpand(
                    self.device.path.as_str().to_string(),
                ));
            }
            DeviceRowMsg::SetExpanded(expanded) => {
                self.expanded = expanded;
                if !expanded {
                    self.renaming = false;
                }
            }
            DeviceRowMsg::SetLanguage(lang) => {
                self.lang = lang;
            }
            DeviceRowMsg::SetBusy(busy) => {
                self.busy = busy;
            }
            DeviceRowMsg::PrimaryActionClicked => {
                if self.device.connected {
                    let _ = sender.output(DeviceRowOutput::Disconnect(self.device.clone()));
                } else if self.device.paired {
                    let _ = sender.output(DeviceRowOutput::Connect(self.device.clone()));
                } else {
                    let _ = sender.output(DeviceRowOutput::Pair(self.device.clone()));
                }
            }
            DeviceRowMsg::ForgetClicked => {
                let _ = sender.output(DeviceRowOutput::Remove(self.device.clone()));
            }
            DeviceRowMsg::CopyMacClicked => {
                if let Some(display) = gdk::Display::default() {
                    display.clipboard().set_text(&self.device.address);
                    let _ = sender.output(DeviceRowOutput::CopiedFeedback(
                        i18n::t(self.lang).mac_copied.to_string(),
                    ));
                }
            }
            DeviceRowMsg::StartRename => {
                self.rename_buffer.set_text(&self.device.alias);
                self.renaming = true;
            }
            DeviceRowMsg::CancelRename => {
                self.renaming = false;
            }
            DeviceRowMsg::SubmitRename => {
                let alias = self.rename_buffer.text().trim().to_string();
                if !alias.is_empty() {
                    self.renaming = false;
                    let _ = sender.output(DeviceRowOutput::Rename {
                        path: self.device.path.as_str().to_string(),
                        alias,
                    });
                }
            }
            DeviceRowMsg::ToggleTrusted(trusted) => {
                if trusted != self.device.trusted {
                    let _ = sender.output(DeviceRowOutput::SetTrusted {
                        path: self.device.path.as_str().to_string(),
                        trusted,
                    });
                }
            }
            DeviceRowMsg::ToggleBlocked(blocked) => {
                if blocked != self.device.blocked {
                    let _ = sender.output(DeviceRowOutput::SetBlocked {
                        path: self.device.path.as_str().to_string(),
                        blocked,
                    });
                }
            }
        }
    }
}

fn primary_action_label(device: &BluetoothDevice, lang: Language) -> &'static str {
    let s = i18n::t(lang);
    if device.connected {
        s.disconnect
    } else if device.paired {
        s.connect
    } else {
        s.pair
    }
}

fn format_subtitle(device: &BluetoothDevice, lang: Language) -> String {
    let s = i18n::t(lang);
    let state = if device.connected {
        s.connected
    } else if device.paired {
        s.paired
    } else {
        s.available
    };

    match device.rssi {
        Some(rssi) => format!("{state} • {rssi} dBm"),
        None => state.to_string(),
    }
}

fn format_metrics(device: &BluetoothDevice, lang: Language) -> String {
    let s = i18n::t(lang);
    let mut parts = Vec::new();
    if let Some(bat) = device.battery {
        parts.push(format!("{}: {bat}%", s.battery));
    }
    if let Some(rssi) = device.rssi {
        parts.push(format!("{}: {rssi} dBm", s.signal_rssi));
    }
    parts.join(" • ")
}

fn format_profiles(uuids: &[String], lang: Language) -> String {
    let mut tags: Vec<&'static str> = Vec::new();
    for uuid in uuids {
        let lower = uuid.to_lowercase();
        let tag = if lower.starts_with("0000110b") || lower.starts_with("0000110a") {
            "Audio (A2DP)"
        } else if lower.starts_with("0000111e") || lower.starts_with("00001108") {
            "Handsfree"
        } else if lower.starts_with("00001124") || lower.starts_with("00001812") {
            "HID"
        } else if lower.starts_with("00001105") || lower.starts_with("00001106") {
            "OBEX"
        } else if lower.starts_with("0000180f") {
            "Battery"
        } else {
            continue;
        };
        if !tags.contains(&tag) {
            tags.push(tag);
        }
    }

    if tags.is_empty() {
        format!("{}: {}", i18n::t(lang).profiles, uuids.len())
    } else {
        format!("{}: {}", i18n::t(lang).profiles, tags.join(", "))
    }
}

pub fn device_icon_name(device: &BluetoothDevice) -> &'static str {
    match device.icon.as_deref() {
        Some("audio-headphones") | Some("audio-headset") => "audio-headphones-symbolic",
        Some("audio-card") | Some("audio-speakers") => "audio-speakers-symbolic",
        Some("input-keyboard") => "input-keyboard-symbolic",
        Some("input-mouse") => "input-mouse-symbolic",
        Some("input-gaming") => "input-gaming-symbolic",
        Some("phone") => "phone-symbolic",
        Some("computer") => "computer-symbolic",
        _ => "bluetooth-symbolic",
    }
}
