mod anim;
mod config;
mod i18n;
mod icons;
mod model;
mod ops;
mod theme;
mod views;
mod widgets;
mod window;

use gtk::{gio, glib, prelude::*};
use std::cell::RefCell;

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

thread_local! {
    /// Pasta a reabrir depois de `app.quit()` (troca de idioma).
    static RESTART: RefCell<Option<Option<gio::File>>> = const { RefCell::new(None) };
}

/// Fecha o app e o abre de novo (em `at`): o idioma vale desde a partida.
pub fn restart(app: &gtk::Application, at: Option<gio::File>) {
    config::flush();
    RESTART.with(|r| r.replace(Some(at)));
    app.quit();
}

fn main() -> glib::ExitCode {
    i18n::init();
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
    let code = app.run();
    if let Some(at) = RESTART.with(RefCell::take) {
        use std::os::unix::process::CommandExt;
        // O binário pode ter sido substituído por uma instalação nova.
        let exe = std::env::current_exe()
            .ok()
            .filter(|p| p.exists())
            .map(Into::into)
            .or_else(|| std::env::args_os().next())
            .unwrap_or_else(|| "burrow".into());
        let mut cmd = std::process::Command::new(exe);
        if let Some(path) = at.and_then(|f| f.path()) {
            cmd.arg(path);
        }
        // Só volta se o exec falhar.
        let err = cmd.exec();
        eprintln!("Não foi possível reabrir o Burrow: {err}");
    }
    code
}
