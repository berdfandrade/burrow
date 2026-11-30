//! Tokens de cor (claro/escuro), CSS do app e cor de destaque.
//!
//! GTK 4.14 não tem variáveis CSS nem `prefers-color-scheme`, então o CSS é
//! gerado: um cabeçalho de `@define-color` para o tema atual + `style.css`.
//! As mesmas cores ficam disponíveis em Rust para os widgets que desenham no
//! próprio `snapshot()`.

use crate::config;
use gtk::{gdk, gio, glib, prelude::*};
use std::cell::{Cell, RefCell};

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub accent: gdk::RGBA,
    pub text: gdk::RGBA,
    pub sub: gdk::RGBA,
    pub tile_sel: gdk::RGBA,
    pub page_bg: gdk::RGBA,
    pub page_border: gdk::RGBA,
    pub page_line: gdk::RGBA,
    pub divider: gdk::RGBA,
}

pub fn rgba(hex: &str) -> gdk::RGBA {
    gdk::RGBA::parse(hex).unwrap_or(gdk::RGBA::BLACK)
}

thread_local! {
    static DARK: Cell<bool> = const { Cell::new(false) };
    static PROVIDER: RefCell<Option<gtk::CssProvider>> = const { RefCell::new(None) };
    static PALETTE: Cell<Option<Palette>> = const { Cell::new(None) };
}

pub fn palette() -> Palette {
    PALETTE.with(|p| {
        p.get().unwrap_or_else(|| {
            let pal = build_palette(DARK.with(Cell::get), &config::get().accent);
            p.set(Some(pal));
            pal
        })
    })
}

fn accent_for(dark: bool, accent: &str) -> String {
    // No escuro o azul padrão fica um pouco mais vivo (#3b7cf0), como no design.
    if dark && accent == "#2f6fde" {
        "#3b7cf0".into()
    } else {
        accent.into()
    }
}

fn build_palette(dark: bool, accent: &str) -> Palette {
    let c = |l: &str, d: &str| rgba(if dark { d } else { l });
    Palette {
        dark,
        accent: rgba(&accent_for(dark, accent)),
        text: c("#1d1f23", "#e6e7ea"),
        sub: c("#6b7079", "#9aa0aa"),
        tile_sel: c("#e9edf3", "#2e323b"),
        page_bg: c("#ffffff", "#2a2d34"),
        page_border: c("#d5d8de", "#3a3d45"),
        page_line: c("#dfe2e7", "#4a4e57"),
        divider: c("#e6e8ec", "#2c2f36"),
    }
}

fn header(dark: bool, accent: &str) -> String {
    let accent = accent_for(dark, accent);
    // Ícones de traço da barra lateral: no escuro, o acento clareado.
    let side_icon = if dark {
        let c = rgba(&accent);
        let m = |v: f32| ((v + (1.0 - v) * 0.35) * 255.0).round() as u8;
        format!("#{:02x}{:02x}{:02x}", m(c.red()), m(c.green()), m(c.blue()))
    } else {
        accent.clone()
    };
    let t: &[(&str, &str, &str)] = &[
        ("b_win", "#ffffff", "#1f2127"),
        ("b_side", "#f1f2f5", "#18191e"),
        ("b_side_border", "#e1e3e8", "#2c2f36"),
        ("b_text", "#1d1f23", "#e6e7ea"),
        ("b_sub", "#6b7079", "#9aa0aa"),
        ("b_div", "#e6e8ec", "#2c2f36"),
        ("b_hover", "#f4f6f9", "#262930"),
        ("b_zebra", "#f7f8fa", "#23252b"),
        ("b_seg", "#eef0f3", "#2a2d34"),
        ("b_seg_on", "#ffffff", "#464a53"),
        ("b_seg_fg", "#555a62", "#b4b8c0"),
        ("b_field", "#eef0f3", "#2a2d34"),
        ("b_footer", "#fafbfc", "#1b1d22"),
        ("b_footer_div", "#eef0f2", "#26282e"),
        ("b_path", "#3b3f46", "#c6c9cf"),
        ("b_path_sep", "#a3a7ae", "#6c717b"),
        ("b_icon", "#3b3f46", "#d0d3d8"),
        ("b_icon_dim", "#a3a7ae", "#5d626b"),
        ("b_tb_hover", "#e9ebef", "#2a2d34"),
        ("b_side_sel", "rgba(0,0,0,.08)", "rgba(255,255,255,.08)"),
        ("b_side_hover", "rgba(0,0,0,.05)", "rgba(255,255,255,.05)"),
        ("b_col_path", "#e3e6ec", "#3a3d45"),
        ("b_btn", "#ffffff", "#2a2d34"),
        ("b_btn_border", "#d5d8de", "#3a3d45"),
        ("b_code", "#f4f5f7", "#2a2d34"),
        ("b_card", "#ffffff", "#1f2127"),
        ("b_card_head", "#f6f7f9", "#24262c"),
        ("b_menu", "#ffffff", "#2a2d34"),
    ];
    let mut s = String::with_capacity(2048);
    for (name, l, d) in t {
        s.push_str(&format!(
            "@define-color {name} {};\n",
            if dark { d } else { l }
        ));
    }
    s.push_str(&format!("@define-color b_accent {accent};\n"));
    s.push_str(&format!("@define-color b_side_icon {side_icon};\n"));
    let seg_fg = if dark {
        "#ffffff".to_string()
    } else {
        accent.clone()
    };
    s.push_str(&format!("@define-color b_seg_on_fg {seg_fg};\n"));
    s
}

fn reload() {
    let dark = DARK.with(Cell::get);
    let accent = config::get().accent;
    PALETTE.with(|p| p.set(Some(build_palette(dark, &accent))));
    crate::icons::clear_cache();
    PROVIDER.with(|p| {
        if let Some(p) = p.borrow().as_ref() {
            p.load_from_string(&(header(dark, &accent) + include_str!("style.css")));
        }
    });
}

pub fn init() {
    let provider = gtk::CssProvider::new();
    if let Some(display) = gdk::Display::default() {
        // Acima do tema do sistema para impor o visual do design.
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
        );
    }
    PROVIDER.with(|p| *p.borrow_mut() = Some(provider));

    // Tema do sistema: o nome do tema GTK dá a resposta na hora; o portal
    // (`color-scheme`) confirma de forma assíncrona e avisa de mudanças.
    // Sem `adw::init()`: ela custava ~280 ms de partida e trazia o visual
    // Adwaita, que o design não usa.
    let forced = std::env::var("BURROW_COLOR_SCHEME").ok();
    match forced.as_deref() {
        Some("dark") => DARK.with(|d| d.set(true)),
        Some("light") => DARK.with(|d| d.set(false)),
        _ => {
            DARK.with(|d| d.set(theme_name_is_dark()));
            if let Some(s) = gtk::Settings::default() {
                s.connect_gtk_theme_name_notify(|_| {
                    if PORTAL.with(|p| p.get()).is_none() {
                        set_dark(theme_name_is_dark());
                    }
                });
            }
            watch_portal();
        }
    }
    reload();
}

thread_local! {
    /// Resposta do portal (None = sem portal ou "sem preferência").
    static PORTAL: Cell<Option<bool>> = const { Cell::new(None) };
    static LISTENERS: RefCell<Vec<Box<dyn Fn()>>> = const { RefCell::new(Vec::new()) };
}

fn theme_name_is_dark() -> bool {
    gtk::Settings::default().is_some_and(|s| {
        s.is_gtk_application_prefer_dark_theme()
            || s.gtk_theme_name()
                .is_some_and(|n| n.to_lowercase().contains("dark"))
    })
}

fn set_dark(dark: bool) {
    if DARK.with(|d| d.replace(dark)) == dark {
        return;
    }
    reload();
    LISTENERS.with(|l| l.borrow().iter().for_each(|f| f()));
}

/// Chamado quando o tema claro/escuro muda.
pub fn connect_changed(f: impl Fn() + 'static) {
    LISTENERS.with(|l| l.borrow_mut().push(Box::new(f)));
}

/// `color-scheme`: 1 = escuro, 2 = claro, 0 = sem preferência.
fn portal_value(v: &glib::Variant) -> Option<bool> {
    let mut v = v.clone();
    while v.is_type(glib::VariantTy::VARIANT) {
        match v.as_variant() {
            Some(inner) => v = inner,
            None => break,
        }
    }
    match v.get::<u32>()? {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

fn apply_portal(value: Option<bool>) {
    PORTAL.with(|p| p.set(value));
    set_dark(value.unwrap_or_else(theme_name_is_dark));
}

fn watch_portal() {
    glib::spawn_future_local(async {
        let Ok(proxy) = gio::DBusProxy::for_bus_future(
            gio::BusType::Session,
            gio::DBusProxyFlags::DO_NOT_LOAD_PROPERTIES,
            None,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
        )
        .await
        else {
            return;
        };
        let args = ("org.freedesktop.appearance", "color-scheme").to_variant();
        if let Ok(res) = proxy
            .call_future("Read", Some(&args), gio::DBusCallFlags::NONE, 2000)
            .await
        {
            apply_portal(portal_value(&res.child_value(0)));
        }
        proxy.connect_g_signal(None, |_, _, signal, params| {
            if signal != "SettingChanged" || params.n_children() < 3 {
                return;
            }
            let ns = params.child_value(0).get::<String>().unwrap_or_default();
            let key = params.child_value(1).get::<String>().unwrap_or_default();
            if ns == "org.freedesktop.appearance" && key == "color-scheme" {
                apply_portal(portal_value(&params.child_value(2)));
            }
        });
        // Mantém o proxy vivo pela duração do app.
        std::mem::forget(proxy);
    });
}

pub fn set_accent(hex: &str) {
    config::update(|c| c.accent = hex.into());
    reload();
}

/// Cores das etiquetas: (nome, cor).
pub const TAGS: [(&str, &str); 4] = [
    ("Trabalho", "#e0763a"),
    ("Pessoal", "#3f9b6b"),
    ("Importante", "#d4483b"),
    ("Ideias", "#7a55c7"),
];

pub fn tag_color(tag: u8) -> Option<gdk::RGBA> {
    (tag as usize)
        .checked_sub(1)
        .and_then(|i| TAGS.get(i))
        .map(|t| rgba(t.1))
}
