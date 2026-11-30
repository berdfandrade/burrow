//! Prévia rápida (barra de espaço): painel flutuante sobre a janela
//! escurecida. Abre crescendo a partir do ícone (mola) e volta encolhendo.
//! Mostra texto, markdown (convertido para Pango markup) e imagens.

use crate::anim::{self, Chan};
use crate::i18n::{tr, trf};
use crate::icons;
use crate::model::{thumbnails::Pixels, FileItem};
use crate::theme;
use crate::widgets::Canvas;
use gtk::{gdk, gdk_pixbuf::Pixbuf, gio, glib, graphene, prelude::*};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};

const MAX_TEXT: usize = 256 * 1024;

struct Inner {
    card: gtk::Box,
    title: gtk::Label,
    open_btn: gtk::Button,
    stack: gtk::Stack,
    text: gtk::TextView,
    picture: gtk::Picture,
    other: Canvas,
    footer: gtk::Label,
    t: Chan,
    from: Cell<Option<graphene::Rect>>,
    open: Cell<bool>,
    item: RefCell<Option<FileItem>>,
    gen: Cell<u32>,
    full: Cell<bool>,
}

#[derive(Clone)]
pub struct QuickLook {
    pub root: Canvas,
    inner: Rc<Inner>,
}

fn icon_button(d: &'static str, tip: &str) -> gtk::Button {
    let b = gtk::Button::builder()
        .child(&Canvas::icon(d, 14, 2.1))
        .tooltip_text(tip)
        .build();
    b.add_css_class("tb");
    b.add_css_class("ql-btn");
    b
}

impl QuickLook {
    pub fn new() -> Self {
        let card = gtk::Box::new(gtk::Orientation::Vertical, 0);
        card.add_css_class("ql-card");
        card.set_size_request(600, 560);
        card.set_halign(gtk::Align::Center);
        card.set_valign(gtk::Align::Center);
        card.set_overflow(gtk::Overflow::Hidden);

        let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        head.add_css_class("ql-head");
        let close = icon_button(icons::CLOSE, tr("Fechar prévia (Espaço)"));
        let full = icon_button(icons::FULLSCREEN, tr("Tela cheia"));
        let title = gtk::Label::builder()
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .build();
        title.add_css_class("ql-title");
        let open_btn = gtk::Button::with_label(tr("Abrir"));
        open_btn.add_css_class("pill-button");
        open_btn.set_valign(gtk::Align::Center);
        head.append(&close);
        head.append(&full);
        head.append(&title);
        head.append(&open_btn);
        card.append(&head);

        // TextView, não Label: o Label mede e quebra o texto inteiro de uma
        // vez (um arquivo de 200 mil linhas travava a janela); o TextView
        // valida o layout aos poucos, só o que está na tela.
        let text = gtk::TextView::builder()
            .editable(false)
            .cursor_visible(false)
            .wrap_mode(gtk::WrapMode::WordChar)
            .build();
        text.add_css_class("ql-text");
        let text_scroll = gtk::ScrolledWindow::builder()
            .child(&text)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        let picture = gtk::Picture::new();
        picture.set_content_fit(gtk::ContentFit::Contain);
        picture.add_css_class("ql-picture");
        // Sem isto o tamanho natural da imagem (até 1600 px) esticava o
        // painel até cobrir a janela; o ScrolledWindow não o repassa.
        let picture_box = gtk::ScrolledWindow::builder()
            .child(&picture)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .build();
        let other = Canvas::new(0, 0);
        let stack = gtk::Stack::new();
        stack.set_vexpand(true);
        stack.add_named(&text_scroll, Some("text"));
        stack.add_named(&picture_box, Some("image"));
        stack.add_named(&other, Some("other"));
        card.append(&stack);

        let footer = gtk::Label::new(None);
        footer.add_css_class("ql-footer");
        card.append(&footer);

        let center = gtk::Box::new(gtk::Orientation::Vertical, 0);
        center.set_hexpand(true);
        center.set_vexpand(true);
        center.append(&card);
        let root = Canvas::with_child(&center);
        root.add_css_class("ql-root");
        root.set_visible(false);

        let inner = Rc::new(Inner {
            card,
            title,
            open_btn,
            stack,
            text,
            picture,
            other,
            footer,
            t: Chan::new(0.0),
            from: Cell::new(None),
            open: Cell::new(false),
            item: RefCell::new(None),
            gen: Cell::new(0),
            full: Cell::new(false),
        });

        let i = Rc::downgrade(&inner);
        root.set_draw(move |c, s, w, h| {
            if let Some(i) = i.upgrade() {
                draw(&i, c, s, w, h);
            }
        });
        let i = Rc::downgrade(&inner);
        inner.other.set_draw(move |c, s, w, h| {
            let Some(item) = i.upgrade().and_then(|i| i.item.borrow().clone()) else {
                return;
            };
            let pal = theme::palette();
            s.save();
            if item.is_dir() {
                s.translate(&graphene::Point::new((w - 140.0) / 2.0, h / 2.0 - 90.0));
                icons::folder(s, 140.0);
            } else {
                s.translate(&graphene::Point::new((w - 110.0) / 2.0, h / 2.0 - 110.0));
                s.append_node(icons::page(c, 110.0, &icons::badge_for(&item.name())));
            }
            s.restore();
            let layout = c.create_pango_layout(Some(tr("Sem prévia para este tipo de arquivo")));
            let (_, lr) = layout.pixel_extents();
            s.translate(&graphene::Point::new(
                (w - lr.width() as f32) / 2.0,
                h / 2.0 + 50.0,
            ));
            s.append_layout(&layout, &pal.sub);
        });

        let this = Self { root, inner };
        let t = this.clone();
        close.connect_clicked(move |_| t.close(None));
        let t = this.clone();
        full.connect_clicked(move |_| t.toggle_full());
        let t = this.clone();
        this.inner.open_btn.connect_clicked(move |b| {
            if let Some(item) = t.inner.item.borrow().as_ref() {
                let file = item.real_file();
                gtk::FileLauncher::new(Some(&file)).launch(
                    b.root().and_downcast_ref::<gtk::Window>(),
                    gio::Cancellable::NONE,
                    |_| {},
                );
            }
        });
        // Clique fora do painel fecha.
        let click = gtk::GestureClick::new();
        let t = this.clone();
        click.connect_pressed(move |g, _, x, y| {
            let inside = t
                .inner
                .card
                .compute_bounds(&t.root)
                .is_some_and(|b| b.contains_point(&graphene::Point::new(x as f32, y as f32)));
            if !inside {
                g.set_state(gtk::EventSequenceState::Claimed);
                t.close(None);
            }
        });
        this.root.add_controller(click);
        this
    }

    pub fn is_open(&self) -> bool {
        self.inner.open.get()
    }

    pub fn item(&self) -> Option<FileItem> {
        self.inner.item.borrow().clone()
    }

    pub fn open(&self, item: &FileItem, from: Option<graphene::Rect>) {
        let i = &self.inner;
        i.from.set(from);
        i.open.set(true);
        self.root.set_visible(true);
        self.set_item(item);
        if !i.t.busy() {
            i.t.set(0.0);
        }
        i.t.spring(
            &self.root,
            &self.root.target(),
            1.0,
            anim::Spring {
                damping: 0.78,
                stiffness: 300.0,
            },
        );
    }

    pub fn close(&self, to: Option<graphene::Rect>) {
        let i = &self.inner;
        if !i.open.replace(false) {
            return;
        }
        if to.is_some() {
            i.from.set(to);
        }
        i.t.spring(&self.root, &self.root.target(), 0.0, anim::SMOOTH);
        let this = self.clone();
        anim::after(if anim::enabled() { 340 } else { 0 }, move || {
            if !this.inner.open.get() {
                this.root.set_visible(false);
                this.inner.picture.set_paintable(None::<&gdk::Paintable>);
                this.inner.text.buffer().set_text("");
            }
        });
    }

    fn toggle_full(&self) {
        let i = &self.inner;
        let full = !i.full.get();
        i.full.set(full);
        if full {
            i.card.set_size_request(-1, -1);
            i.card.set_halign(gtk::Align::Fill);
            i.card.set_valign(gtk::Align::Fill);
            i.card.add_css_class("full");
        } else {
            i.card.set_size_request(600, 560);
            i.card.set_halign(gtk::Align::Center);
            i.card.set_valign(gtk::Align::Center);
            i.card.remove_css_class("full");
        }
    }

    /// Troca o arquivo mostrado (setas ← →).
    pub fn set_item(&self, item: &FileItem) {
        let i = &self.inner;
        i.item.replace(Some(item.clone()));
        let gen = i.gen.get().wrapping_add(1);
        i.gen.set(gen);
        LATEST.store(gen, Ordering::Relaxed);
        i.title.set_text(&item.name());
        let ct = item.content_type();
        let kind = item.kind();
        let size = if item.is_dir() {
            String::new()
        } else {
            format!(" · {}", super::fmt_size(item.size()))
        };
        i.footer.set_text(&trf(
            "{}{} · ← → para navegar, espaço para fechar",
            &[&kind, &size],
        ));
        // Tipo genérico (arquivo sem extensão): examina o conteúdo antes.
        if item.type_is_generic() {
            // Painel em branco (sem piscar "sem prévia") até a resposta.
            i.text.buffer().set_text("");
            i.stack.set_visible_child_name("text");
            i.open_btn.set_label(tr("Abrir"));
            let (this, item) = (self.clone(), item.clone());
            glib::spawn_future_local(async move {
                let ct = item.resolve_type().await;
                if this.inner.gen.get() == gen {
                    this.show(&item, ct, gen);
                }
            });
            return;
        }
        self.show(item, ct, gen);
    }

    /// Mostra o conteúdo de `item` conforme o tipo `ct`.
    fn show(&self, item: &FileItem, ct: String, gen: u32) {
        let i = &self.inner;
        let app = gio::AppInfo::default_for_type(&ct, false);
        i.open_btn.set_label(&match &app {
            Some(a) => trf("Abrir com {}", &[&a.name()]),
            None => tr("Abrir").into(),
        });
        i.open_btn.set_visible(!item.is_dir());

        let file = item.real_file();
        let name = item.name().to_lowercase();
        let is_md = name.ends_with(".md") || name.ends_with(".markdown") || ct == "text/markdown";
        let is_text = !item.is_dir()
            && (is_md
                || gio::content_type_is_a(&ct, "text/plain")
                || ct == "application/json"
                || ct.starts_with("text/"));
        let is_image = ct.starts_with("image/");
        let this = self.clone();
        let weak = item.downgrade();
        if is_text {
            i.text.buffer().set_text("");
            i.stack.set_visible_child_name("text");
            glib::spawn_future_local(async move {
                let Some(text) = read_text(&file).await else {
                    return;
                };
                if this.inner.gen.get() != gen || weak.upgrade().is_none() {
                    return;
                }
                let view = &this.inner.text;
                let buf = view.buffer();
                buf.set_text("");
                let (mx, my) = if is_md { (40, 28) } else { (24, 20) };
                view.set_left_margin(mx);
                view.set_right_margin(mx);
                view.set_top_margin(my);
                view.set_bottom_margin(my);
                if is_md {
                    view.remove_css_class("mono");
                    let m = markdown_to_markup(&text, theme::palette().dark);
                    if gtk::pango::parse_markup(&m, '\0').is_ok() {
                        buf.insert_markup(&mut buf.start_iter(), &m);
                    } else {
                        buf.set_text(&text);
                    }
                } else {
                    view.add_css_class("mono");
                    buf.set_text(&text);
                }
                buf.place_cursor(&buf.start_iter());
            });
        } else if is_image {
            i.picture.set_paintable(item.thumb().as_ref());
            i.stack.set_visible_child_name("image");
            glib::spawn_future_local(async move {
                let tex = decode(&file, 1600, Some(gen)).await;
                if this.inner.gen.get() == gen {
                    if let Some(t) = tex {
                        this.inner.picture.set_paintable(Some(&t));
                    }
                }
            });
        } else if let Some(t) = item.thumb() {
            i.picture.set_paintable(Some(&t));
            i.stack.set_visible_child_name("image");
        } else {
            i.stack.set_visible_child_name("other");
            i.other.queue_draw();
        }
    }
}

fn draw(i: &Inner, root: &Canvas, s: &gtk::Snapshot, w: f32, h: f32) {
    let t = i.t.get() as f32;
    let a = t.clamp(0.0, 1.0);
    s.append_color(
        &gdk::RGBA::new(28.0 / 255.0, 32.0 / 255.0, 40.0 / 255.0, 0.32 * a),
        &graphene::Rect::new(0.0, 0.0, w, h),
    );
    let Some(child) = root.child() else { return };
    let Some(cb) = i.card.compute_bounds(root) else {
        return;
    };
    let from = i.from.get().unwrap_or_else(|| {
        graphene::Rect::new(
            cb.x() + cb.width() * 0.4,
            cb.y() + cb.height() * 0.4,
            cb.width() * 0.2,
            cb.height() * 0.2,
        )
    });
    let k = anim::lerp((from.width() / cb.width().max(1.0)).max(0.05), 1.0, t);
    let ccx = cb.x() + cb.width() / 2.0;
    let ccy = cb.y() + cb.height() / 2.0;
    let x = anim::lerp(from.x() + from.width() / 2.0, ccx, t);
    let y = anim::lerp(from.y() + from.height() / 2.0, ccy, t);
    s.save();
    s.push_opacity((t * 2.5).clamp(0.0, 1.0) as f64);
    s.translate(&graphene::Point::new(x, y));
    s.scale(k, k);
    s.translate(&graphene::Point::new(-ccx, -ccy));
    root.snapshot_child(&child, s);
    s.pop();
    s.restore();
}

async fn read_text(file: &gio::File) -> Option<String> {
    let stream = file.read_future(glib::Priority::DEFAULT).await.ok()?;
    let bytes = stream
        .read_bytes_future(MAX_TEXT, glib::Priority::DEFAULT)
        .await
        .ok()?;
    // Corta num limite de caractere e troca NUL (o GtkTextBuffer recusa).
    let mut s = String::from_utf8_lossy(&bytes).replace('\0', "\u{fffd}");
    if bytes.len() == MAX_TEXT {
        s.push_str("\n…");
    }
    Some(s)
}

/// Geração da prévia mais recente, lida pelas threads de decodificação:
/// segurando a seta, as imagens que já ficaram para trás nem são abertas.
static LATEST: AtomicU32 = AtomicU32::new(0);

/// Carrega uma imagem em background, reduzida para caber em `max` px.
pub async fn load_texture(file: &gio::File, max: i32) -> Option<gdk::Texture> {
    decode(file, max, None).await
}

async fn decode(file: &gio::File, max: i32, gen: Option<u32>) -> Option<gdk::Texture> {
    let path = file.path()?;
    let px = gio::spawn_blocking(move || {
        if gen.is_some_and(|g| g != LATEST.load(Ordering::Relaxed)) {
            return None;
        }
        let (_, w, h) = Pixbuf::file_info(&path)?;
        let pb = if w <= max && h <= max {
            Pixbuf::from_file(&path).ok()
        } else {
            Pixbuf::from_file_at_scale(&path, max, max, true).ok()
        }?;
        Some(Pixels::from_pixbuf(&pb))
    })
    .await
    .ok()
    .flatten()?;
    Some(px.texture())
}

fn inline(s: &str) -> String {
    // `s` já está escapado; só trata `código`, **negrito** e *itálico*.
    // As tags ficam sempre bem aninhadas (`**a *b** c*` não invalida o
    // documento): fechar uma tag fecha e reabre as que estão por dentro.
    fn toggle(out: &mut String, open: &mut Vec<&'static str>, tag: &'static str) {
        if let Some(pos) = open.iter().position(|t| *t == tag) {
            for t in open[pos..].iter().rev() {
                out.push_str(&format!("</{t}>"));
            }
            open.remove(pos);
            for t in &open[pos..] {
                out.push_str(&format!("<{t}>"));
            }
        } else {
            out.push_str(&format!("<{tag}>"));
            open.push(tag);
        }
    }
    // `a * b` (asterisco solto entre espaços) não é ênfase.
    fn lone_star(prev: char, next: Option<&char>) -> bool {
        prev.is_whitespace() && next.is_none_or(|n| n.is_whitespace())
    }
    let mut out = String::with_capacity(s.len() + 16);
    let mut open: Vec<&'static str> = Vec::new();
    let mut prev = ' ';
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        let code = open.contains(&"tt");
        match c {
            '`' => toggle(&mut out, &mut open, "tt"),
            '*' if !code && chars.peek() == Some(&'*') => {
                chars.next();
                toggle(&mut out, &mut open, "b");
            }
            '*' if !code && !lone_star(prev, chars.peek()) => toggle(&mut out, &mut open, "i"),
            c => out.push(c),
        }
        prev = c;
    }
    for t in open.iter().rev() {
        out.push_str(&format!("</{t}>"));
    }
    out
}

/// Markdown simples → Pango markup (títulos, listas, código, ênfase).
pub fn markdown_to_markup(md: &str, dark: bool) -> String {
    let code_bg = if dark { "#2a2d34" } else { "#f4f5f7" };
    let sub = if dark { "#9aa0aa" } else { "#4a4f57" };
    let mut out = String::new();
    let mut in_code = false;
    // Linhas seguidas de um parágrafo viram uma só (quebra simples = espaço).
    let mut para = String::new();
    let flush = |para: &mut String, out: &mut String| {
        if !para.is_empty() {
            out.push_str(&inline(&glib::markup_escape_text(para)));
            out.push('\n');
            para.clear();
        }
    };
    for line in md.lines() {
        let t = line.trim_start();
        let plain = !in_code
            && !t.is_empty()
            && !t.starts_with('#')
            && !t.starts_with("```")
            && !t.starts_with("- ")
            && !t.starts_with("* ")
            && !t.starts_with("+ ")
            && !t.starts_with("> ")
            && !t.starts_with('|')
            && !(t.len() >= 3 && t.chars().all(|c| c == '-' || c == '*' || c == '_'));
        if plain {
            if !para.is_empty() {
                para.push(' ');
            }
            para.push_str(t);
            continue;
        }
        flush(&mut para, &mut out);
        let esc = glib::markup_escape_text(line);
        if t.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            out.push_str(&format!("<span font_family=\"monospace\" size=\"small\" background=\"{code_bg}\"> {esc} </span>\n"));
            continue;
        }
        if let Some(h) = t.strip_prefix("# ") {
            out.push_str(&format!(
                "<span size=\"xx-large\" weight=\"bold\">{}</span>\n",
                inline(&glib::markup_escape_text(h))
            ));
        } else if let Some(h) = t.strip_prefix("## ") {
            // Um respiro antes do subtítulo, sem somar com a linha vazia do texto.
            if !out.is_empty() && !out.ends_with("\n\n") {
                out.push('\n');
            }
            out.push_str(&format!(
                "<span size=\"x-large\" weight=\"bold\">{}</span>\n",
                inline(&glib::markup_escape_text(h))
            ));
        } else if let Some(h) = t.strip_prefix("### ").or_else(|| t.strip_prefix("#### ")) {
            // Um respiro antes do subtítulo, sem somar com a linha vazia do texto.
            if !out.is_empty() && !out.ends_with("\n\n") {
                out.push('\n');
            }
            out.push_str(&format!(
                "<span size=\"large\" weight=\"bold\">{}</span>\n",
                inline(&glib::markup_escape_text(h))
            ));
        } else if let Some(li) = t
            .strip_prefix("- ")
            .or_else(|| t.strip_prefix("* "))
            .or_else(|| t.strip_prefix("+ "))
        {
            let indent = (line.len() - t.len()) / 2;
            out.push_str(&format!(
                "{}  •  {}\n",
                "    ".repeat(indent),
                inline(&glib::markup_escape_text(li))
            ));
        } else if let Some(q) = t.strip_prefix("> ") {
            out.push_str(&format!(
                "<span foreground=\"{sub}\"><i>  ▏{}</i></span>\n",
                inline(&glib::markup_escape_text(q))
            ));
        } else if t.chars().all(|c| c == '-' || c == '*' || c == '_') && t.len() >= 3 {
            out.push_str(&format!("<span foreground=\"{sub}\">──────────</span>\n"));
        } else {
            out.push_str(&inline(&esc));
            out.push('\n');
        }
    }
    flush(&mut para, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_is_valid_markup() {
        let md = "# Título\n\nTexto com **negrito**, *itálico* e `código` <tag> & mais.\n\n- item\n```\nlet a = 1 < 2;\n```\n\n**a *b** c* e `x **y` z** e 2 * 3";
        let m = markdown_to_markup(md, false);
        assert!(gtk::pango::parse_markup(&m, '\0').is_ok(), "{m}");
        assert!(m.contains("<b>a <i>b</i></b><i> c</i>"), "{m}");
    }
}
