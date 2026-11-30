//! Preferências mínimas em `~/.config/burrow/settings` (chave=valor).
//! O arquivo tem poucos bytes; é lido uma vez antes de a janela aparecer e
//! gravado de forma assíncrona.

use gtk::{gio, glib, prelude::*};
use std::cell::RefCell;

#[derive(Clone)]
pub struct Config {
    pub accent: String,
    pub show_hidden: bool,
    pub view: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            accent: "#2f6fde".into(),
            show_hidden: false,
            view: "icons".into(),
        }
    }
}

pub const ACCENTS: [(&str, &str); 4] = [
    ("Azul", "#2f6fde"),
    ("Laranja", "#d9772b"),
    ("Verde", "#2f9e7e"),
    ("Roxo", "#8a5cd6"),
];

thread_local! {
    static CONFIG: RefCell<Option<Config>> = const { RefCell::new(None) };
}

fn path() -> std::path::PathBuf {
    glib::user_config_dir().join("burrow").join("settings")
}

pub fn get() -> Config {
    CONFIG.with(|c| {
        c.borrow_mut()
            .get_or_insert_with(|| {
                let mut cfg = Config::default();
                if let Ok(text) = std::fs::read_to_string(path()) {
                    for line in text.lines() {
                        match line.split_once('=') {
                            Some(("accent", v)) if ACCENTS.iter().any(|a| a.1 == v) => {
                                cfg.accent = v.into()
                            }
                            Some(("hidden", v)) => cfg.show_hidden = v == "true",
                            Some(("view", v)) if ["icons", "list", "columns"].contains(&v) => {
                                cfg.view = v.into()
                            }
                            _ => {}
                        }
                    }
                }
                cfg
            })
            .clone()
    })
}

pub fn update(f: impl FnOnce(&mut Config)) {
    let mut cfg = get();
    f(&mut cfg);
    let text = format!(
        "accent={}\nhidden={}\nview={}\n",
        cfg.accent, cfg.show_hidden, cfg.view
    );
    CONFIG.with(|c| *c.borrow_mut() = Some(cfg));
    let file = gio::File::for_path(path());
    glib::spawn_future_local(async move {
        if let Some(dir) = file.parent() {
            let _ = dir.make_directory_future(glib::Priority::LOW).await;
        }
        let _ = file
            .replace_contents_future(
                text.into_bytes(),
                None,
                false,
                gio::FileCreateFlags::REPLACE_DESTINATION,
            )
            .await;
    });
}
