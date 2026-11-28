mod device_row;

use std::sync::mpsc as std_mpsc;
use std::thread;
use std::time::Duration;

use futures::StreamExt;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use relm4::factory::FactoryVecDeque;
use relm4::gtk;
use relm4::gtk::gdk;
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

pub struct BluetoothApp {
    config: AppConfig,
    cmd_tx: mpsc::UnboundedSender<BackendCmd>,
    devices_factory: FactoryVecDeque<DeviceRow>,
    snapshot: BluetoothSnapshot,
    expanded_path: Option<String>,
    busy: bool,
    status_message: Option<String>,
    pairing_prompt: Option<PairingPrompt>,
    pairing_entry: gtk::EntryBuffer,
}

#[derive(Debug)]
pub enum AppMsg {
    SnapshotUpdated(BluetoothSnapshot),
    BackendStatus(Option<String>),
    BackendError(String),
    SetBusy(bool),
    AgentPrompt(Option<PairingPrompt>),
    PowerSwitchChanged(bool),
    ToggleScan,
    ToggleVisibility,
    DeviceRow(DeviceRowOutput),
    PairingConfirm(bool),
    PairingSubmitText,
    PairingCancelText,
    EscapePressed,
    CloseRequested,
}

#[relm4::component(pub)]
impl SimpleComponent for BluetoothApp {
    type Init = AppConfig;
    type Input = AppMsg;
    type Output = ();

    view! {
        #[root]
        gtk::Window {
            set_default_width: model.config.window_width,
            set_default_height: model.config.window_height,
            add_css_class: "bt-menu-window",

            #[name = "shell"]
            gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                set_spacing: 10,
                set_margin_all: 14,
                add_css_class: "bt-menu-shell",

                // Cabeçalho
                gtk::Box {
                    set_orientation: gtk::Orientation::Horizontal,
                    set_spacing: 8,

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
                        #[watch]
                        set_tooltip_text: Some(i18n::t(model.config.language).visibility_tooltip),
                        #[watch]
                        set_sensitive: adapter_powered(&model.snapshot),
                        connect_clicked => AppMsg::ToggleVisibility,

                        gtk::Image {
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
                        #[watch]
                        set_tooltip_text: Some(i18n::t(model.config.language).scan_tooltip),
                        #[watch]
                        set_sensitive: adapter_powered(&model.snapshot),
                        connect_clicked => AppMsg::ToggleScan,

                        gtk::Box {
                            set_orientation: gtk::Orientation::Horizontal,
                            gtk::Image {
                                set_icon_name: Some("view-refresh-symbolic"),
                                #[watch]
                                set_visible: !adapter_discovering(&model.snapshot),
                            },
                            gtk::Spinner {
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

                        // Confirmação / Autorização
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

                        // Entrada de PIN / Passkey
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
                gtk::ScrolledWindow {
                    set_vexpand: true,
                    set_hscrollbar_policy: gtk::PolicyType::Never,

                    #[local_ref]
                    devices_list -> gtk::ListBox {
                        set_selection_mode: gtk::SelectionMode::None,
                        add_css_class: "bt-list",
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

        let close_on_focus_loss = config.close_on_focus_loss;
        root.connect_is_active_notify(move |win| {
            if close_on_focus_loss && !win.is_active() {
                win.close();
            }
        });

        let close_sender = sender.input_sender().clone();
        root.connect_close_request(move |_| {
            let _ = close_sender.send(AppMsg::CloseRequested);
            gtk::glib::Propagation::Proceed
        });

        let model = Self {
            config,
            cmd_tx,
            devices_factory,
            snapshot: BluetoothSnapshot::default(),
            expanded_path: None,
            busy: false,
            status_message: None,
            pairing_prompt: None,
            pairing_entry: gtk::EntryBuffer::new(None::<&str>),
        };

        let devices_list = model.devices_factory.widget();
        let widgets = view_output!();
        ComponentParts { model, widgets }
    }

    fn update(&mut self, msg: Self::Input, _sender: ComponentSender<Self>) {
        match msg {
            AppMsg::SnapshotUpdated(snap) => {
                self.snapshot = snap;
                self.rebuild_device_list();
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
                    if self.expanded_path.as_deref() == Some(path.as_str()) {
                        self.expanded_path = None;
                    } else {
                        self.expanded_path = Some(path);
                    }
                    self.sync_row_expansion();
                }
                DeviceRowOutput::Connect(dev) => {
                    self.busy = true;
                    self.sync_row_busy();
                    let _ = self
                        .cmd_tx
                        .send(BackendCmd::Connect(dev.path.as_str().to_string()));
                }
                DeviceRowOutput::Disconnect(dev) => {
                    self.busy = true;
                    self.sync_row_busy();
                    let _ = self
                        .cmd_tx
                        .send(BackendCmd::Disconnect(dev.path.as_str().to_string()));
                }
                DeviceRowOutput::Pair(dev) => {
                    self.busy = true;
                    self.sync_row_busy();
                    let _ = self.cmd_tx.send(BackendCmd::Pair {
                        path: dev.path.as_str().to_string(),
                        auto_trust: self.config.auto_trust_on_pair,
                    });
                }
                DeviceRowOutput::Remove(dev) => {
                    self.busy = true;
                    self.sync_row_busy();
                    let _ = self
                        .cmd_tx
                        .send(BackendCmd::Remove(dev.path.as_str().to_string()));
                }
                DeviceRowOutput::Rename { path, alias } => {
                    let _ = self
                        .cmd_tx
                        .send(BackendCmd::RenameDevice { path, alias });
                }
                DeviceRowOutput::SetTrusted { path, trusted } => {
                    let _ = self
                        .cmd_tx
                        .send(BackendCmd::SetTrusted { path, trusted });
                }
                DeviceRowOutput::SetBlocked { path, blocked } => {
                    let _ = self
                        .cmd_tx
                        .send(BackendCmd::SetBlocked { path, blocked });
                }
                DeviceRowOutput::CopiedFeedback(msg) => {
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
            AppMsg::EscapePressed => {
                self.shutdown_backend();
                if let Some(app) = gtk::gio::Application::default() {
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
            // Atualiza o switch sem disparar novo comando D-Bus.
            widgets.power_switch.set_active(powered);
        }
    }
}

impl BluetoothApp {
    fn rebuild_device_list(&mut self) {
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

    fn sync_row_expansion(&self) {
        for i in 0..self.devices_factory.len() {
            if let Some(row) = self.devices_factory.get(i) {
                let expanded = self.expanded_path.as_deref() == Some(row.device.path.as_str());
                self.devices_factory
                    .send(i, DeviceRowMsg::SetExpanded(expanded));
            }
        }
    }

    fn sync_row_busy(&self) {
        for i in 0..self.devices_factory.len() {
            self.devices_factory.send(i, DeviceRowMsg::SetBusy(self.busy));
        }
    }

    fn shutdown_backend(&self) {
        let (done_tx, done_rx) = std_mpsc::sync_channel(1);
        if self.cmd_tx.send(BackendCmd::Shutdown(done_tx)).is_ok() {
            let _ = done_rx.recv_timeout(Duration::from_millis(500));
        }
    }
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

            // Configura visibilidade inicial conforme preferência.
            match config.discoverable_mode {
                DiscoverableMode::WhileOpen | DiscoverableMode::Always => {
                    let _ = manager.set_discoverable(true, Some(0)).await;
                }
                DiscoverableMode::Hidden => {
                    let _ = manager.set_discoverable(false, None).await;
                }
                DiscoverableMode::Temporary => {
                    let _ = manager
                        .set_discoverable(true, Some(config.discoverable_timeout_secs))
                        .await;
                }
            }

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
                                if config.discoverable_mode == DiscoverableMode::WhileOpen {
                                    let _ = manager.set_discoverable(false, None).await;
                                }
                                let _ = unregister_agent(manager.connection()).await;
                                let _ = done_tx.send(());
                                break;
                            }
                            BackendCmd::RespondPairing(reply) => {
                                if let Some(resp) = pending_agent.take() {
                                    deliver_pairing_reply(resp, reply);
                                }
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
                        handle_agent_event(event, &devices, &mut pending_agent, &ui_tx);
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

enum PendingResponder {
    Confirm(oneshot::Sender<Result<(), AgentError>>),
    Pin(oneshot::Sender<Result<String, AgentError>>),
    Passkey(oneshot::Sender<Result<u32, AgentError>>),
}

fn deliver_pairing_reply(pending: PendingResponder, reply: PairingReply) {
    match (pending, reply) {
        (PendingResponder::Confirm(tx), PairingReply::Confirm(true)) => {
            let _ = tx.send(Ok(()));
        }
        (PendingResponder::Confirm(tx), _) => {
            let _ = tx.send(Err(AgentError::Rejected("Rejeitado".into())));
        }
        (PendingResponder::Pin(tx), PairingReply::Text(Some(pin))) => {
            let _ = tx.send(Ok(pin));
        }
        (PendingResponder::Pin(tx), _) => {
            let _ = tx.send(Err(AgentError::Canceled("Cancelado".into())));
        }
        (PendingResponder::Passkey(tx), PairingReply::Text(Some(raw))) => {
            let res = raw
                .parse::<u32>()
                .map_err(|_| AgentError::Rejected("Passkey inválida".into()));
            let _ = tx.send(res);
        }
        (PendingResponder::Passkey(tx), _) => {
            let _ = tx.send(Err(AgentError::Canceled("Cancelado".into())));
        }
    }
}

fn handle_agent_event(
    event: AgentEvent,
    devices: &[BluetoothDevice],
    pending: &mut Option<PendingResponder>,
    ui_tx: &relm4::Sender<AppMsg>,
) {
    let label_for = |path: &str| -> String {
        devices
            .iter()
            .find(|d| d.path.as_str() == path)
            .map(|d| d.alias.clone())
            .unwrap_or_else(|| path.to_string())
    };

    match event {
        AgentEvent::RequestConfirmation {
            device,
            passkey,
            responder,
        } => {
            *pending = Some(PendingResponder::Confirm(responder));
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
            *pending = Some(PendingResponder::Confirm(responder));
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
            *pending = Some(PendingResponder::Confirm(responder));
            let _ = ui_tx.send(AppMsg::AgentPrompt(Some(PairingPrompt::Authorize {
                device_label: label_for(device.as_str()),
                detail: Some(uuid),
            })));
        }
        AgentEvent::Cancel | AgentEvent::Release => {
            *pending = None;
            let _ = ui_tx.send(AppMsg::AgentPrompt(None));
        }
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
        BackendCmd::Connect(path) => {
            if *started_discovery {
                let _ = manager.stop_discovery().await;
                *started_discovery = false;
            }
            match ObjectPath::try_from(path.as_str()) {
                Ok(p) => {
                    let r = manager.connect_device(p).await;
                    let _ = ui_tx.send(AppMsg::SetBusy(false));
                    r
                }
                Err(e) => Err(zbus::Error::Variant(e)),
            }
        }
        BackendCmd::Disconnect(path) => match ObjectPath::try_from(path.as_str()) {
            Ok(p) => {
                let r = manager.disconnect_device(p).await;
                let _ = ui_tx.send(AppMsg::SetBusy(false));
                r
            }
            Err(e) => Err(zbus::Error::Variant(e)),
        },
        BackendCmd::Pair { path, auto_trust } => {
            if *started_discovery {
                let _ = manager.stop_discovery().await;
                *started_discovery = false;
            }
            match ObjectPath::try_from(path.as_str()) {
                Ok(p) => {
                    let r = manager.pair_device(p, auto_trust).await;
                    let _ = ui_tx.send(AppMsg::SetBusy(false));
                    r
                }
                Err(e) => Err(zbus::Error::Variant(e)),
            }
        }
        BackendCmd::Remove(path) => match ObjectPath::try_from(path.as_str()) {
            Ok(p) => {
                let r = manager.remove_device(p).await;
                let _ = ui_tx.send(AppMsg::SetBusy(false));
                r
            }
            Err(e) => Err(zbus::Error::Variant(e)),
        },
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
        BackendCmd::RespondPairing(_) | BackendCmd::Shutdown(_) => Ok(()),
    };

    if let Err(e) = res {
        let _ = ui_tx.send(AppMsg::BackendError(friendly_bluez_error(&e)));
    } else {
        let _ = ui_tx.send(AppMsg::BackendStatus(None));
    }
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
