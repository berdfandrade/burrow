//! Linha de base para as medições do README: uma janela GTK4 vazia.
//! `BASELINE_ADW=1` mede o custo de `adw::init()`; `BASELINE_EXIT=1` fecha sozinho.
use gtk::{glib, prelude::*};

fn main() -> glib::ExitCode {
    let app = gtk::Application::builder()
        .application_id("io.github.Burrow.Baseline")
        .build();
    if std::env::var_os("BASELINE_ADW").is_some() {
        app.connect_startup(|_| {
            let t = glib::monotonic_time();
            adw::init().unwrap();
            eprintln!("adw_init_ms={}", (glib::monotonic_time() - t) / 1000);
        });
    }
    app.connect_activate(|app| {
        let w = gtk::ApplicationWindow::builder()
            .application(app)
            .default_width(1160)
            .default_height(700)
            .build();
        w.connect_map(|w| {
            let clock = w.frame_clock().unwrap();
            clock.connect_after_paint(|_| {
                static ONCE: std::sync::Once = std::sync::Once::new();
                ONCE.call_once(|| eprintln!("perf first_frame_us={}", glib::real_time()));
            });
        });
        w.present();
        if std::env::var_os("BASELINE_EXIT").is_some() {
            glib::timeout_add_local_once(std::time::Duration::from_millis(2500), move || w.close());
        }
    });
    app.run()
}
