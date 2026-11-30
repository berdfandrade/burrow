mod anim;
mod config;
mod icons;
mod model;
mod ops;
mod theme;
mod views;
mod widgets;
mod window;

use gtk::{gio, glib, prelude::*};

const APP_ID: &str = "io.github.Burrow";

/// Diagnóstico (`BURROW_SHOT`/`BURROW_PERF`) roda como instância própria,
/// sem repassar para um Burrow já aberto.
fn flags() -> gio::ApplicationFlags {
    let diag =
        std::env::var_os("BURROW_SHOT").is_some() || std::env::var_os("BURROW_PERF").is_some();
    if diag {
        gio::ApplicationFlags::HANDLES_OPEN | gio::ApplicationFlags::NON_UNIQUE
    } else {
        gio::ApplicationFlags::HANDLES_OPEN
    }
}

fn main() -> glib::ExitCode {
    let app = gtk::Application::builder()
        .application_id(APP_ID)
        .flags(flags())
        .build();

    app.connect_startup(|_| {
        theme::init();
    });
    app.connect_activate(|app| window::Win::new(app, None).present());
    app.connect_open(|app, files, _| {
        for f in files {
            window::Win::new(app, Some(f.clone())).present();
        }
    });
    app.run()
}
