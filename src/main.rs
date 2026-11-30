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

fn main() -> glib::ExitCode {
    let app = gtk::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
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
