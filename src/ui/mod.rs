use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use relm4::gtk;
use relm4::gtk::gdk;
use relm4::gtk::prelude::*;
use relm4::prelude::*;

use crate::config::{self, AppConfig};
use crate::i18n;

pub struct BluetoothApp {
    config: AppConfig,
}

#[derive(Debug)]
pub enum AppMsg {
    EscapePressed,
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

                gtk::Label {
                    set_label: i18n::t(model.config.language).app_title,
                    set_halign: gtk::Align::Start,
                    add_css_class: "bt-title",
                },

                gtk::Label {
                    set_label: i18n::t(model.config.language).connecting_bluez,
                    set_halign: gtk::Align::Start,
                    add_css_class: "bt-status",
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

        let model = Self { config };
        let widgets = view_output!();
        ComponentParts { model, widgets }
    }

    fn update(&mut self, msg: Self::Input, _sender: ComponentSender<Self>) {
        match msg {
            AppMsg::EscapePressed => {
                if let Some(app) = gtk::gio::Application::default() {
                    app.quit();
                }
            }
        }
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
