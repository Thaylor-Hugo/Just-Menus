use std::path::Path;

use gtk::gio;
use gtk::prelude::*;

/// Impede que rolar o mouse sobre um `gtk::SpinButton` altere o valor sem foco explícito.
pub fn disable_scroll_until_focused(spin: &gtk::SpinButton) {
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

/// Abre um arquivo local usando o `gtk::FileLauncher` nativo do sistema.
pub fn open_file_safe(path: &Path) {
    let file = gio::File::for_path(path);
    let launcher = gtk::FileLauncher::new(Some(&file));
    launcher.launch(None::<&gtk::Window>, None::<&gio::Cancellable>, |_| {});
}

/// Abre uma URL externa usando o `gtk::UriLauncher` nativo do GTK4.
pub fn open_uri_safe(uri: &str) {
    let launcher = gtk::UriLauncher::new(uri);
    launcher.launch(None::<&gtk::Window>, None::<&gio::Cancellable>, |res| {
        if let Err(e) = res {
            tracing::warn!("Falha ao abrir URL: {e}");
        }
    });
}
