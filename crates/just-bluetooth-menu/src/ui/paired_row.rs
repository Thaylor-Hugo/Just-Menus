use relm4::gtk;
use relm4::gtk::gdk;
use relm4::gtk::prelude::*;
use relm4::prelude::*;

use crate::dbus::bluetooth::BluetoothDevice;
use crate::i18n::{self, Language};
use crate::ui::device_row::device_icon_name;

#[derive(Debug, Clone)]
pub struct PairedRowInit {
    pub device: BluetoothDevice,
    pub lang: Language,
    pub expanded: bool,
    pub busy: bool,
}

#[derive(Debug, Clone)]
pub struct PairedRow {
    pub device: BluetoothDevice,
    pub lang: Language,
    pub expanded: bool,
    pub busy: bool,
    pub renaming: bool,
    pub rename_buffer: gtk::EntryBuffer,
}

#[derive(Debug)]
pub enum PairedRowMsg {
    ToggleExpandClicked,
    SetExpanded(bool),
    SetLanguage(Language),
    SetBusy(bool),
    CopyMacClicked,
    StartRename,
    CancelRename,
    SubmitRename,
    ToggleTrusted(bool),
    ToggleBlocked(bool),
    ConnectOrDisconnect,
    ForgetClicked,
}

#[derive(Debug)]
pub enum PairedRowOutput {
    ToggleExpand(String),
    Connect(BluetoothDevice),
    Disconnect(BluetoothDevice),
    Remove(BluetoothDevice),
    Rename { path: String, alias: String },
    SetTrusted { path: String, trusted: bool },
    SetBlocked { path: String, blocked: bool },
    CopiedFeedback(String),
}

#[relm4::factory(pub)]
impl FactoryComponent for PairedRow {
    type Init = PairedRowInit;
    type Input = PairedRowMsg;
    type Output = PairedRowOutput;
    type CommandOutput = ();
    type ParentWidget = gtk::ListBox;

    view! {
        gtk::Box {
            set_orientation: gtk::Orientation::Vertical,
            set_spacing: 4,
            #[watch]
            set_css_classes: if self.device.connected {
                &["bt-row", "bt-row-connected"]
            } else {
                &["bt-row"]
            },

            gtk::Button {
                set_has_frame: false,
                set_hexpand: true,
                add_css_class: "bt-row-expand-btn",
                connect_clicked => PairedRowMsg::ToggleExpandClicked,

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
                            set_label: &format_paired_subtitle(&self.device, self.lang),
                            set_halign: gtk::Align::Start,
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

            gtk::Revealer {
                set_transition_type: gtk::RevealerTransitionType::SlideDown,
                #[watch]
                set_reveal_child: self.expanded,

                gtk::Box {
                    set_orientation: gtk::Orientation::Vertical,
                    set_spacing: 6,
                    add_css_class: "bt-details-box",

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
                            connect_clicked => PairedRowMsg::CopyMacClicked,
                        },
                    },

                    gtk::Box {
                        set_orientation: gtk::Orientation::Horizontal,
                        set_spacing: 6,
                        #[watch]
                        set_visible: self.renaming,

                        gtk::Entry {
                            set_hexpand: true,
                            set_buffer: &self.rename_buffer,
                            #[watch]
                            set_placeholder_text: Some(i18n::t(self.lang).rename_placeholder),
                            connect_activate => PairedRowMsg::SubmitRename,
                        },

                        gtk::Button {
                            #[watch]
                            set_label: i18n::t(self.lang).save,
                            add_css_class: "bt-connect-btn",
                            connect_clicked => PairedRowMsg::SubmitRename,
                        },

                        gtk::Button {
                            #[watch]
                            set_label: i18n::t(self.lang).cancel,
                            add_css_class: "bt-action-btn",
                            connect_clicked => PairedRowMsg::CancelRename,
                        },
                    },

                    gtk::Box {
                        set_orientation: gtk::Orientation::Horizontal,
                        set_spacing: 8,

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
                                sender.input(PairedRowMsg::ToggleTrusted(state));
                                gtk::glib::Propagation::Proceed
                            },
                        },
                    },

                    gtk::Box {
                        set_orientation: gtk::Orientation::Horizontal,
                        set_spacing: 8,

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
                                sender.input(PairedRowMsg::ToggleBlocked(state));
                                gtk::glib::Propagation::Proceed
                            },
                        },
                    },

                    gtk::Box {
                        set_orientation: gtk::Orientation::Horizontal,
                        set_spacing: 6,

                        gtk::Button {
                            #[watch]
                            set_label: if self.device.connected {
                                i18n::t(self.lang).disconnect
                            } else {
                                i18n::t(self.lang).connect
                            },
                            #[watch]
                            set_css_classes: if self.device.connected {
                                &["bt-action-btn"]
                            } else {
                                &["bt-connect-btn"]
                            },
                            #[watch]
                            set_sensitive: !self.busy,
                            connect_clicked => PairedRowMsg::ConnectOrDisconnect,
                        },

                        gtk::Button {
                            #[watch]
                            set_label: i18n::t(self.lang).rename,
                            add_css_class: "bt-action-btn",
                            #[watch]
                            set_visible: !self.renaming,
                            connect_clicked => PairedRowMsg::StartRename,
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
                            connect_clicked => PairedRowMsg::ForgetClicked,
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
            PairedRowMsg::ToggleExpandClicked => {
                let _ = sender.output(PairedRowOutput::ToggleExpand(
                    self.device.path.as_str().to_string(),
                ));
            }
            PairedRowMsg::SetExpanded(expanded) => {
                self.expanded = expanded;
                if !expanded {
                    self.renaming = false;
                }
            }
            PairedRowMsg::SetLanguage(lang) => {
                self.lang = lang;
            }
            PairedRowMsg::SetBusy(busy) => {
                self.busy = busy;
            }
            PairedRowMsg::CopyMacClicked => {
                if let Some(display) = gdk::Display::default() {
                    display.clipboard().set_text(&self.device.address);
                    let _ = sender.output(PairedRowOutput::CopiedFeedback(
                        i18n::t(self.lang).mac_copied.to_string(),
                    ));
                }
            }
            PairedRowMsg::StartRename => {
                self.rename_buffer.set_text(&self.device.alias);
                self.renaming = true;
            }
            PairedRowMsg::CancelRename => {
                self.renaming = false;
            }
            PairedRowMsg::SubmitRename => {
                let alias = self.rename_buffer.text().trim().to_string();
                if !alias.is_empty() {
                    self.renaming = false;
                    let _ = sender.output(PairedRowOutput::Rename {
                        path: self.device.path.as_str().to_string(),
                        alias,
                    });
                }
            }
            PairedRowMsg::ToggleTrusted(trusted) => {
                if trusted != self.device.trusted {
                    let _ = sender.output(PairedRowOutput::SetTrusted {
                        path: self.device.path.as_str().to_string(),
                        trusted,
                    });
                }
            }
            PairedRowMsg::ToggleBlocked(blocked) => {
                if blocked != self.device.blocked {
                    let _ = sender.output(PairedRowOutput::SetBlocked {
                        path: self.device.path.as_str().to_string(),
                        blocked,
                    });
                }
            }
            PairedRowMsg::ConnectOrDisconnect => {
                if self.device.connected {
                    let _ = sender.output(PairedRowOutput::Disconnect(self.device.clone()));
                } else {
                    let _ = sender.output(PairedRowOutput::Connect(self.device.clone()));
                }
            }
            PairedRowMsg::ForgetClicked => {
                let _ = sender.output(PairedRowOutput::Remove(self.device.clone()));
            }
        }
    }
}

fn format_paired_subtitle(device: &BluetoothDevice, lang: Language) -> String {
    let s = i18n::t(lang);
    let state = if device.connected {
        s.connected
    } else {
        s.paired
    };
    format!("{state} • {}", device.address)
}
