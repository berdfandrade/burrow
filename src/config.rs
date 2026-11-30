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
    /// Id do tema: `auto`, um embutido ou o nome de um arquivo `.theme`.
    pub theme: String,
    /// Zoom da grade de ícones (1.0 = 100%).
    pub zoom: f32,
    /// Família da fonte da interface; vazio = fonte do sistema.
    pub font: String,
    /// Escala do texto (1.0 = tamanhos do design).
    pub text_scale: f32,
    /// Idioma: `auto` (o do sistema), `pt` ou `en`.
    pub lang: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            accent: "#2f6fde".into(),
            show_hidden: false,
            view: "icons".into(),
            theme: "auto".into(),
            zoom: 1.0,
            font: String::new(),
            text_scale: 1.0,
            lang: "auto".into(),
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
                            Some(("accent", v)) if gtk::gdk::RGBA::parse(v).is_ok() => {
                                cfg.accent = v.into()
                            }
                            Some(("theme", v)) if is_theme_id(v) => cfg.theme = v.into(),
                            Some(("zoom", v)) => {
                                if let Ok(z) = v.parse::<f32>() {
                                    cfg.zoom = z.clamp(0.5, 3.0);
                                }
                            }
                            Some(("font", v)) if is_font_family(v) => cfg.font = v.into(),
                            Some(("text_scale", v)) => {
                                if let Ok(k) = v.parse::<f32>() {
                                    cfg.text_scale = k.clamp(0.8, 1.4);
                                }
                            }
                            Some(("lang", v)) if ["auto", "pt", "en"].contains(&v) => {
                                cfg.lang = v.into()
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

/// Ids de tema seguros para virar nome de arquivo.
pub fn is_theme_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Tamanhos de texto oferecidos no menu (rótulo, escala).
pub const TEXT_SCALES: [(&str, f32); 4] = [
    ("Pequeno", 0.9),
    ("Normal", 1.0),
    ("Grande", 1.1),
    ("Muito grande", 1.25),
];

/// Nome de família que pode ir entre aspas no CSS sem escapar nada.
pub fn is_font_family(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c, '"' | '\\' | ';' | '{' | '}'))
}

fn serialize(cfg: &Config) -> String {
    format!(
        "accent={}\nhidden={}\nview={}\ntheme={}\nzoom={}\nfont={}\ntext_scale={}\nlang={}\n",
        cfg.accent,
        cfg.show_hidden,
        cfg.view,
        cfg.theme,
        cfg.zoom,
        cfg.font,
        cfg.text_scale,
        cfg.lang
    )
}

/// Grava agora, de forma síncrona (antes de reiniciar o app).
pub fn flush() {
    let p = path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(p, serialize(&get()));
}

pub fn update(f: impl FnOnce(&mut Config)) {
    let mut cfg = get();
    f(&mut cfg);
    let text = serialize(&cfg);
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
