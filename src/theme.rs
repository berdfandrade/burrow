//! Temas: tokens de cor, CSS do app e cor de destaque.
//!
//! Um tema é uma base (claro, escuro ou "segue o sistema") mais substituições
//! de tokens. Há temas embutidos e temas do usuário em
//! `~/.config/burrow/themes/*.theme` (chave = valor), recarregados ao vivo.
//!
//! GTK 4.14 não tem variáveis CSS nem `prefers-color-scheme`, então o CSS é
//! gerado: um cabeçalho de `@define-color` + `style.css`. As mesmas cores
//! ficam em [`Palette`] para os widgets que desenham no próprio `snapshot()`.

use crate::config;
use gtk::{gdk, gio, glib, prelude::*};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;

/// (token, claro, escuro). Os nomes viram `@b_<token>` no CSS e são as
/// chaves aceitas nos arquivos `.theme`.
const TOKENS: &[(&str, &str, &str)] = &[
    ("win", "#ffffff", "#1f2127"),
    ("side", "#f1f2f5", "#18191e"),
    ("side_border", "#e1e3e8", "#2c2f36"),
    ("text", "#1d1f23", "#e6e7ea"),
    ("sub", "#6b7079", "#9aa0aa"),
    ("div", "#e6e8ec", "#2c2f36"),
    ("hover", "#f4f6f9", "#262930"),
    ("zebra", "#f7f8fa", "#23252b"),
    ("seg", "#eef0f3", "#2a2d34"),
    ("seg_on", "#ffffff", "#464a53"),
    ("seg_fg", "#555a62", "#b4b8c0"),
    ("field", "#eef0f3", "#2a2d34"),
    ("footer", "#fafbfc", "#1b1d22"),
    ("footer_div", "#eef0f2", "#26282e"),
    ("path", "#3b3f46", "#c6c9cf"),
    ("path_sep", "#a3a7ae", "#6c717b"),
    ("icon", "#3b3f46", "#d0d3d8"),
    ("icon_dim", "#a3a7ae", "#5d626b"),
    ("tb_hover", "#e9ebef", "#2a2d34"),
    ("side_sel", "rgba(0,0,0,0.08)", "rgba(255,255,255,0.08)"),
    ("side_hover", "rgba(0,0,0,0.05)", "rgba(255,255,255,0.05)"),
    ("col_path", "#e3e6ec", "#3a3d45"),
    ("btn", "#ffffff", "#2a2d34"),
    ("btn_border", "#d5d8de", "#3a3d45"),
    ("code", "#f4f5f7", "#2a2d34"),
    ("card", "#ffffff", "#1f2127"),
    ("card_head", "#f6f7f9", "#24262c"),
    ("menu", "#ffffff", "#2a2d34"),
    ("menu_border", "rgba(0,0,0,0.12)", "rgba(255,255,255,0.08)"),
    ("tile_sel", "#e9edf3", "#2e323b"),
    ("page_bg", "#ffffff", "#2a2d34"),
    ("page_border", "#d5d8de", "#3a3d45"),
    ("page_line", "#dfe2e7", "#4a4e57"),
    ("folder_back", "#4f8fe6", "#4f8fe6"),
    ("folder_front", "#79aef2", "#79aef2"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Base {
    Auto,
    Light,
    Dark,
}

#[derive(Clone)]
pub struct Theme {
    pub id: String,
    pub name: String,
    pub base: Base,
    /// Cor de destaque sugerida (aplicada ao escolher o tema).
    pub accent: Option<String>,
    overrides: Vec<(String, gdk::RGBA)>,
    pub user: bool,
}

fn builtin(id: &str, name: &str, base: Base, accent: Option<&str>, o: &[(&str, &str)]) -> Theme {
    Theme {
        id: id.into(),
        name: name.into(),
        base,
        accent: accent.map(Into::into),
        overrides: o.iter().map(|(k, v)| ((*k).into(), rgba(v))).collect(),
        user: false,
    }
}

fn builtins() -> Vec<Theme> {
    vec![
        builtin("auto", "Sistema", Base::Auto, None, &[]),
        builtin("claro", "Claro", Base::Light, None, &[]),
        builtin("escuro", "Escuro", Base::Dark, None, &[]),
        builtin(
            "areia",
            "Areia",
            Base::Light,
            Some("#c0763a"),
            &[
                ("win", "#fbf8f3"),
                ("side", "#f3eee5"),
                ("side_border", "#e6dfd2"),
                ("text", "#2b2620"),
                ("sub", "#7a7064"),
                ("div", "#ebe4d8"),
                ("hover", "#f6f1e8"),
                ("zebra", "#f8f4ec"),
                ("seg", "#efe8dc"),
                ("field", "#efe8dc"),
                ("footer", "#f8f4ed"),
                ("footer_div", "#ece5d9"),
                ("tile_sel", "#efe6d6"),
                ("tb_hover", "#ece4d6"),
                ("col_path", "#e9e0d0"),
                ("card_head", "#f6f1e8"),
                ("btn_border", "#ddd3c3"),
                ("page_border", "#ddd3c3"),
                ("menu", "#fffdf9"),
                ("code", "#f3eee5"),
                ("path", "#4a4238"),
                ("folder_back", "#d08a4a"),
                ("folder_front", "#e8ad72"),
            ],
        ),
        builtin(
            "floresta",
            "Floresta",
            Base::Dark,
            Some("#3fae7c"),
            &[
                ("win", "#18201c"),
                ("side", "#121915"),
                ("side_border", "#24302a"),
                ("text", "#e3ece6"),
                ("sub", "#94a89c"),
                ("div", "#24302a"),
                ("hover", "#1f2a24"),
                ("zebra", "#1c2520"),
                ("seg", "#223029"),
                ("seg_on", "#2f4238"),
                ("field", "#223029"),
                ("footer", "#141b17"),
                ("footer_div", "#1f2823"),
                ("tile_sel", "#26352d"),
                ("tb_hover", "#223029"),
                ("col_path", "#2c3b33"),
                ("btn", "#223029"),
                ("btn_border", "#31433a"),
                ("code", "#223029"),
                ("card", "#18201c"),
                ("card_head", "#1c2621"),
                ("menu", "#1f2a24"),
                ("page_bg", "#223029"),
                ("page_border", "#31433a"),
                ("page_line", "#3d5247"),
                ("folder_back", "#3c9a6c"),
                ("folder_front", "#62bb8e"),
            ],
        ),
        builtin(
            "meia-noite",
            "Meia-noite",
            Base::Dark,
            Some("#8a7cf0"),
            &[
                ("win", "#14152a"),
                ("side", "#0f1022"),
                ("side_border", "#23254a"),
                ("text", "#e6e6f5"),
                ("sub", "#9a9cc0"),
                ("div", "#23254a"),
                ("hover", "#1c1e3a"),
                ("zebra", "#181a34"),
                ("seg", "#1f2142"),
                ("seg_on", "#33366a"),
                ("field", "#1f2142"),
                ("footer", "#111226"),
                ("footer_div", "#1d1f3d"),
                ("tile_sel", "#262950"),
                ("tb_hover", "#1f2142"),
                ("col_path", "#2d3060"),
                ("btn", "#1f2142"),
                ("btn_border", "#33366a"),
                ("code", "#1f2142"),
                ("card", "#16172e"),
                ("card_head", "#1a1c36"),
                ("menu", "#1c1e3a"),
                ("page_bg", "#1f2142"),
                ("page_border", "#33366a"),
                ("page_line", "#44487e"),
                ("folder_back", "#6f63d8"),
                ("folder_front", "#9a90f0"),
            ],
        ),
    ]
}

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
    pub folder_back: gdk::RGBA,
    pub folder_front: gdk::RGBA,
}

pub fn rgba(s: &str) -> gdk::RGBA {
    gdk::RGBA::parse(s).unwrap_or(gdk::RGBA::BLACK)
}

thread_local! {
    static SYSTEM_DARK: Cell<bool> = const { Cell::new(false) };
    /// Resposta do portal (None = sem portal ou "sem preferência").
    static PORTAL: Cell<Option<bool>> = const { Cell::new(None) };
    static FORCED: Cell<Option<bool>> = const { Cell::new(None) };
    static PROVIDER: RefCell<Option<gtk::CssProvider>> = const { RefCell::new(None) };
    static PALETTE: Cell<Option<Palette>> = const { Cell::new(None) };
    static USER_THEMES: RefCell<Vec<Theme>> = const { RefCell::new(Vec::new()) };
    static MONITOR: RefCell<Option<gio::FileMonitor>> = const { RefCell::new(None) };
    static LISTENERS: RefCell<Vec<Box<dyn Fn()>>> = const { RefCell::new(Vec::new()) };
    static LIST_LISTENERS: RefCell<Vec<Box<dyn Fn()>>> = const { RefCell::new(Vec::new()) };
}

/// Todos os temas: embutidos e depois os do usuário.
pub fn themes() -> Vec<Theme> {
    let mut v = builtins();
    USER_THEMES.with(|u| v.extend(u.borrow().iter().cloned()));
    v
}

fn current() -> Theme {
    // `BURROW_THEME` força um tema sem gravar no config (diagnóstico).
    let id = std::env::var("BURROW_THEME").unwrap_or_else(|_| config::get().theme);
    themes()
        .into_iter()
        .find(|t| t.id == id)
        .unwrap_or_else(|| builtins().remove(0))
}

fn is_dark_for(t: &Theme) -> bool {
    if let Some(f) = FORCED.with(Cell::get) {
        return f;
    }
    match t.base {
        Base::Light => false,
        Base::Dark => true,
        Base::Auto => SYSTEM_DARK.with(Cell::get),
    }
}

/// Cores resolvidas do tema atual (token → cor).
fn resolve() -> (bool, HashMap<&'static str, gdk::RGBA>, gdk::RGBA) {
    let t = current();
    let dark = is_dark_for(&t);
    let mut map: HashMap<&'static str, gdk::RGBA> = TOKENS
        .iter()
        .map(|(k, l, d)| (*k, rgba(if dark { d } else { l })))
        .collect();
    for (k, v) in &t.overrides {
        if let Some((key, _, _)) = TOKENS.iter().find(|(n, _, _)| n == k) {
            map.insert(key, *v);
        }
    }
    let mut accent = config::get().accent;
    // No escuro o azul padrão fica um pouco mais vivo (#3b7cf0), como no design.
    if dark && accent == "#2f6fde" {
        accent = "#3b7cf0".into();
    }
    (dark, map, rgba(&accent))
}

fn css_color(c: &gdk::RGBA) -> String {
    // Reescrito a partir do valor já validado: nada do arquivo vai cru ao CSS.
    format!(
        "rgba({},{},{},{:.3})",
        (c.red() * 255.0).round() as u8,
        (c.green() * 255.0).round() as u8,
        (c.blue() * 255.0).round() as u8,
        c.alpha()
    )
}

fn mix(a: &gdk::RGBA, b: &gdk::RGBA, t: f32) -> gdk::RGBA {
    gdk::RGBA::new(
        a.red() + (b.red() - a.red()) * t,
        a.green() + (b.green() - a.green()) * t,
        a.blue() + (b.blue() - a.blue()) * t,
        1.0,
    )
}

fn reload() {
    let (dark, map, accent) = resolve();
    let get = |k: &str| map.get(k).copied().unwrap_or(gdk::RGBA::BLACK);
    PALETTE.with(|p| {
        p.set(Some(Palette {
            dark,
            accent,
            text: get("text"),
            sub: get("sub"),
            tile_sel: get("tile_sel"),
            page_bg: get("page_bg"),
            page_border: get("page_border"),
            page_line: get("page_line"),
            divider: get("div"),
            folder_back: get("folder_back"),
            folder_front: get("folder_front"),
        }))
    });
    crate::icons::clear_cache();

    let mut s = String::with_capacity(4096);
    for (k, _, _) in TOKENS {
        s.push_str(&format!("@define-color b_{k} {};\n", css_color(&get(k))));
    }
    s.push_str(&format!("@define-color b_accent {};\n", css_color(&accent)));
    // Ícones da barra lateral: no escuro, o acento clareado.
    let side_icon = if dark {
        mix(&accent, &gdk::RGBA::WHITE, 0.35)
    } else {
        accent
    };
    s.push_str(&format!(
        "@define-color b_side_icon {};\n",
        css_color(&side_icon)
    ));
    let seg_fg = if dark { gdk::RGBA::WHITE } else { accent };
    s.push_str(&format!(
        "@define-color b_seg_on_fg {};\n",
        css_color(&seg_fg)
    ));
    let cfg = config::get();
    s.push_str(&scale_font_sizes(include_str!("style.css"), cfg.text_scale));
    if config::is_font_family(&cfg.font) {
        // Herdada por todos os widgets (o .mono mantém a monoespaçada).
        s.push_str(&format!(
            "\nwindow, popover, tooltip {{ font-family: \"{}\"; }}\n",
            cfg.font
        ));
    }
    PROVIDER.with(|p| {
        if let Some(p) = p.borrow().as_ref() {
            p.load_from_string(&s);
        }
    });
    // Widgets do tema do sistema (diálogos) seguem claro/escuro.
    if let Some(st) = gtk::Settings::default() {
        if st.is_gtk_application_prefer_dark_theme() != dark {
            st.set_gtk_application_prefer_dark_theme(dark);
        }
    }
    LISTENERS.with(|l| l.borrow().iter().for_each(|f| f()));
}

pub fn palette() -> Palette {
    PALETTE.with(|p| p.get()).unwrap_or_else(|| {
        reload();
        PALETTE.with(|p| p.get()).expect("paleta")
    })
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

    // Claro/escuro do sistema: o nome do tema GTK dá a resposta na hora; o
    // portal (`color-scheme`) confirma de forma assíncrona e avisa de
    // mudanças. Sem `adw::init()`: custava ~280 ms de partida.
    match std::env::var("BURROW_COLOR_SCHEME").as_deref() {
        Ok("dark") => FORCED.with(|f| f.set(Some(true))),
        Ok("light") => FORCED.with(|f| f.set(Some(false))),
        _ => {}
    }
    SYSTEM_DARK.with(|d| d.set(theme_name_is_dark()));
    if let Some(s) = gtk::Settings::default() {
        s.connect_gtk_theme_name_notify(|_| {
            if PORTAL.with(Cell::get).is_none() {
                set_system_dark(theme_name_is_dark());
            }
        });
    }
    watch_portal();
    load_user_themes();
    watch_user_themes();
    reload();
}

fn theme_name_is_dark() -> bool {
    gtk::Settings::default().is_some_and(|s| {
        s.gtk_theme_name()
            .is_some_and(|n| n.to_lowercase().contains("dark"))
    })
}

fn set_system_dark(dark: bool) {
    if SYSTEM_DARK.with(|d| d.replace(dark)) != dark && current().base == Base::Auto {
        reload();
    }
}

/// Chamado quando as cores mudam (tema, claro/escuro, destaque).
pub fn connect_changed(f: impl Fn() + 'static) {
    LISTENERS.with(|l| l.borrow_mut().push(Box::new(f)));
}

/// Chamado quando a lista de temas muda (arquivos adicionados/removidos).
pub fn connect_list_changed(f: impl Fn() + 'static) {
    LIST_LISTENERS.with(|l| l.borrow_mut().push(Box::new(f)));
}

pub fn set_theme(id: &str) {
    let Some(t) = themes().into_iter().find(|t| t.id == id) else {
        return;
    };
    config::update(|c| {
        c.theme = t.id.clone();
        if let Some(a) = &t.accent {
            c.accent = a.clone();
        }
    });
    reload();
}

/// Fonte da interface (`None` = do sistema) e escala do texto.
pub fn set_font(family: Option<&str>, scale: f32) {
    config::update(|c| {
        c.font = family
            .filter(|f| config::is_font_family(f))
            .unwrap_or_default()
            .into();
        c.text_scale = scale.clamp(0.8, 1.4);
    });
    reload();
}

/// Multiplica cada `font-size: Npx` do CSS por `k`.
fn scale_font_sizes(css: &str, k: f32) -> String {
    if (k - 1.0).abs() < 1e-3 {
        return css.to_owned();
    }
    const KEY: &str = "font-size: ";
    let mut out = String::with_capacity(css.len() + 64);
    let mut rest = css;
    while let Some(i) = rest.find(KEY) {
        let (head, tail) = rest.split_at(i + KEY.len());
        out.push_str(head);
        let digits = tail
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(0);
        match (
            tail[..digits].parse::<f32>(),
            tail[digits..].starts_with("px"),
        ) {
            (Ok(px), true) => {
                out.push_str(&format!("{:.1}", px * k));
                rest = &tail[digits..];
            }
            _ => rest = tail,
        }
    }
    out.push_str(rest);
    out
}

pub fn set_accent(hex: &str) {
    config::update(|c| c.accent = hex.into());
    reload();
}

// ----------------------------------------------------------- temas do usuário

pub fn themes_dir() -> PathBuf {
    glib::user_config_dir().join("burrow").join("themes")
}

/// Lê um arquivo `.theme`. Linhas inválidas são ignoradas (com aviso).
pub fn parse_theme(id: &str, text: &str) -> Theme {
    let mut t = Theme {
        id: id.into(),
        name: id.into(),
        base: Base::Dark,
        accent: None,
        overrides: Vec::new(),
        user: true,
    };
    for (n, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            if !line.is_empty() {
                eprintln!("burrow: {id}.theme:{}: linha ignorada", n + 1);
            }
            continue;
        };
        // `#` também começa cores: dentro do valor, só é comentário depois
        // de um espaço ("#3fb6c9  # azul").
        let v = v.trim();
        let v = v
            .find([' ', '\t'])
            .and_then(|i| v[i..].find('#').map(|j| i + j))
            .map_or(v, |c| v[..c].trim());
        let k = k.trim();
        match k {
            "name" | "nome" => t.name = v.chars().take(40).collect(),
            "base" => {
                t.base = match v {
                    "claro" | "light" => Base::Light,
                    "auto" | "sistema" => Base::Auto,
                    _ => Base::Dark,
                }
            }
            "accent" | "destaque" => match gdk::RGBA::parse(v) {
                Ok(c) => t.accent = Some(c.to_string()),
                Err(_) => eprintln!("burrow: {id}.theme:{}: cor inválida", n + 1),
            },
            _ if TOKENS.iter().any(|(name, _, _)| *name == k) => match gdk::RGBA::parse(v) {
                Ok(c) => t.overrides.push((k.into(), c)),
                Err(_) => eprintln!("burrow: {id}.theme:{}: cor inválida para {k}", n + 1),
            },
            _ => eprintln!("burrow: {id}.theme:{}: chave desconhecida {k}", n + 1),
        }
    }
    t
}

fn load_user_themes() {
    // Poucos arquivos de poucos bytes, como o settings: leitura direta.
    let mut list = Vec::new();
    if let Ok(rd) = std::fs::read_dir(themes_dir()) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("theme") {
                continue;
            }
            let Some(id) = p.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let id = format!("user-{id}");
            if !config::is_theme_id(&id) {
                continue;
            }
            if let Ok(text) = std::fs::read_to_string(&p) {
                list.push(parse_theme(&id, &text));
            }
        }
    }
    list.sort_by_key(|t| t.name.to_lowercase());
    USER_THEMES.with(|u| *u.borrow_mut() = list);
}

fn watch_user_themes() {
    let dir = gio::File::for_path(themes_dir());
    let Ok(mon) = dir.monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE)
    else {
        return;
    };
    mon.set_rate_limit(300);
    mon.connect_changed(|_, _, _, ev| {
        use gio::FileMonitorEvent as E;
        if matches!(
            ev,
            E::ChangesDoneHint | E::Deleted | E::Created | E::MovedIn | E::MovedOut | E::Renamed
        ) {
            load_user_themes();
            LIST_LISTENERS.with(|l| l.borrow().iter().for_each(|f| f()));
            if current().user || config::get().theme.starts_with("user-") {
                reload();
            }
        }
    });
    MONITOR.with(|m| *m.borrow_mut() = Some(mon));
}

const EXAMPLE: &str = "\
# Tema de exemplo do Burrow. Copie este arquivo com outro nome para criar
# um tema novo; o Burrow recarrega ao salvar. Cores: #rrggbb, #rgb, rgb() ou rgba().
name = Oceano
base = escuro          # claro | escuro | auto
accent = #3fb6c9

win = #0f1b24
side = #0b151c
side_border = #1d2e3a
text = #e2eef3
sub = #8fa7b3
div = #1d2e3a
hover = #16252f
zebra = #13212a
seg = #18303d
seg_on = #24485a
field = #18303d
footer = #0d1820
footer_div = #172631
tile_sel = #1c3442
menu = #16252f
card = #0f1b24
card_head = #13232d
page_bg = #18303d
page_border = #26465a
folder_back = #2e8fb0
folder_front = #5ab6d4

# Outros tokens: seg_fg path path_sep icon icon_dim tb_hover side_sel
# side_hover col_path btn btn_border code menu_border page_line
";

/// Cria a pasta de temas com um exemplo (se vazia) e a devolve.
pub async fn ensure_themes_dir() -> gio::File {
    let dir = gio::File::for_path(themes_dir());
    if let Some(parent) = dir.parent() {
        let _ = parent.make_directory_future(glib::Priority::DEFAULT).await;
    }
    let _ = dir.make_directory_future(glib::Priority::DEFAULT).await;
    let example = dir.child("oceano.theme");
    if USER_THEMES.with(|u| u.borrow().is_empty()) {
        let _ = example
            .replace_contents_future(
                EXAMPLE.as_bytes().to_vec(),
                None,
                false,
                gio::FileCreateFlags::NONE,
            )
            .await;
    }
    dir
}

// ------------------------------------------------------------------- portal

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
    set_system_dark(value.unwrap_or_else(theme_name_is_dark));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_font_sizes() {
        let css = "a { font-size: 13px; } b { font-size: 1.5em; } c { font-size: 11px }";
        assert_eq!(
            scale_font_sizes(css, 1.1),
            "a { font-size: 14.3px; } b { font-size: 1.5em; } c { font-size: 12.1px }"
        );
    }

    #[test]
    fn parses_theme_file() {
        let t = parse_theme(
            "user-x",
            "# comentário\nname = Teste\nbase = claro\naccent = #ff0000 # vermelho\nwin = rgba(1,2,3,0.5)\nfoo = #fff\nside = não-é-cor\n",
        );
        assert_eq!(t.name, "Teste");
        assert!(t.base == Base::Light);
        assert!(t.accent.is_some());
        assert_eq!(t.overrides.len(), 1);
        assert_eq!(t.overrides[0].0, "win");
    }

    #[test]
    fn example_theme_is_clean() {
        let t = parse_theme("user-oceano", EXAMPLE);
        assert_eq!(t.name, "Oceano");
        assert!(t.base == Base::Dark);
        assert_eq!(t.overrides.len(), 21);
    }
}
