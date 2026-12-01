use std::cell::Cell;
use std::rc::Rc;

use gtk::gdk;
use gtk::prelude::*;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use crate::config::CoreConfig;

/// Configura uma janela GTK4 como overlay `wlr-layer-shell` para Hyprland/Wayland.
pub fn configure_layer_shell(window: &impl IsA<gtk::Window>, core: &CoreConfig, namespace: &str) {
    if !gtk4_layer_shell::is_supported() {
        tracing::warn!("gtk4-layer-shell não suportado neste compositor; abrindo como janela padrão");
        return;
    }

    window.init_layer_shell();
    window.set_layer(Layer::Overlay);
    window.set_keyboard_mode(KeyboardMode::OnDemand);
    window.set_namespace(Some(namespace));
    apply_layer_anchor(window, core);
}

/// Atualiza âncora e margens da janela `layer-shell` em tempo real.
pub fn apply_layer_anchor(window: &impl IsA<gtk::Window>, core: &CoreConfig) {
    let anchor = core.anchor.as_str();
    window.set_anchor(Edge::Top, anchor.contains("top"));
    window.set_anchor(Edge::Bottom, anchor.contains("bottom"));
    window.set_anchor(Edge::Left, anchor.contains("left"));
    window.set_anchor(Edge::Right, anchor.contains("right"));

    window.set_margin(Edge::Top, core.margin_top);
    window.set_margin(Edge::Right, core.margin_right);
    window.set_margin(Edge::Bottom, core.margin_bottom);
    window.set_margin(Edge::Left, core.margin_left);
}

/// Conecta `Esc` e perda de foco respeitando o `gtk::Popover` do menu de opções.
pub fn setup_close_handlers<W, F>(
    window: &W,
    menu_popover: &gtk::Popover,
    close_on_focus_loss: &Rc<Cell<bool>>,
    on_escape: F,
) where
    W: IsA<gtk::Window> + IsA<gtk::Widget> + Clone + 'static,
    F: Fn() + 'static,
{
    let key_controller = gtk::EventControllerKey::new();
    key_controller.connect_key_pressed(move |_, key, _, _| {
        if key == gdk::Key::Escape {
            on_escape();
            gtk::glib::Propagation::Stop
        } else {
            gtk::glib::Propagation::Proceed
        }
    });
    window.add_controller(key_controller);

    let was_active = Cell::new(false);
    let popover_ref = menu_popover.clone();
    let flag_focus = Rc::clone(close_on_focus_loss);
    window.connect_is_active_notify(move |win| {
        if win.is_active() {
            was_active.set(true);
        } else if flag_focus.get() && was_active.get() && !popover_ref.is_visible() {
            win.close();
        }
    });

    let win_weak = window.downgrade();
    let flag_popover = Rc::clone(close_on_focus_loss);
    menu_popover.connect_closed(move |_| {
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
}
