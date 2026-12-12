//! Ícones desenhados em código (traços SVG via `gsk::Path`) e cache de
//! render nodes para pastas e páginas de arquivo: cada combinação é gravada
//! uma vez e reaproveitada por todos os itens.

use crate::theme;
use gtk::{gdk, graphene, gsk, pango, prelude::*};
use std::cell::RefCell;
use std::collections::HashMap;

// Ícones de traço (viewBox 24×24) tirados do design.
pub const RECENT: &str = "M12 7v5l3 2M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0z";
pub const HOME: &str = "M3 11l9-7 9 7v9a1 1 0 0 1-1 1h-5v-6H9v6H4a1 1 0 0 1-1-1z";
pub const DESKTOP: &str = "M3 5h18v11H3zM8 20h8M12 16v4";
pub const DOCS: &str = "M7 3h7l5 5v13H7zM14 3v5h5";
pub const DOWNLOAD: &str = "M12 4v11M7 10l5 5 5-5M5 20h14";
pub const IMAGES: &str = "M4 5h16v14H4zM4 16l5-5 4 4 3-3 4 4";
pub const CODE: &str = "M8 8l-4 4 4 4M16 8l4 4-4 4M14 5l-4 14";
pub const FS: &str = "M4 6h16v12H4zM9 15l6-6";
pub const DISK: &str = "M4 14h16v5H4zM6 14l2-9h8l2 9";
pub const NET: &str =
    "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM3 12h18M12 3c3 3 3 15 0 18M12 3c-3 3-3 15 0 18";
pub const TRASH: &str = "M5 7h14M10 7V4h4v3M6 7l1 13h10l1-13";
pub const BACK: &str = "M15 5l-7 7 7 7";
pub const FORWARD: &str = "M9 5l7 7-7 7";
pub const GRID: &str = "M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z";
pub const LIST: &str = "M9 6h11M9 12h11M9 18h11M4 6h.01M4 12h.01M4 18h.01";
pub const COLUMNS: &str = "M3 5h18v14H3zM9 5v14M15 5v14";
pub const EYE: &str =
    "M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12zM12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6z";
pub const NEW_FOLDER: &str =
    "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM12 10v6M9 13h6";
pub const SEARCH: &str = "M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14zM20 20l-4-4";
pub const CLOSE: &str = "M6 6l12 12M18 6L6 18";
pub const MINUS: &str = "M6 12h12";
pub const PLUS: &str = "M12 6v12M6 12h12";
pub const FULLSCREEN: &str = "M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5";
pub const CHEVRON: &str = "M9 5l7 7-7 7";
pub const LOCK: &str = "M7 11V8a5 5 0 0 1 10 0v3M5 11h14v10H5z";

thread_local! {
    static PATHS: RefCell<HashMap<&'static str, gsk::Path>> = RefCell::new(HashMap::new());
    static NODES: RefCell<HashMap<String, gsk::RenderNode>> = RefCell::new(HashMap::new());
}

pub fn path(d: &'static str) -> gsk::Path {
    PATHS.with(|p| {
        p.borrow_mut()
            .entry(d)
            .or_insert_with(|| gsk::Path::parse(d).expect("caminho SVG inválido"))
            .clone()
    })
}

pub fn clear_cache() {
    NODES.with(|n| n.borrow_mut().clear());
}

fn cached(key: String, build: impl FnOnce(&gtk::Snapshot)) -> gsk::RenderNode {
    if let Some(n) = NODES.with(|n| n.borrow().get(&key).cloned()) {
        return n;
    }
    let snap = gtk::Snapshot::new();
    build(&snap);
    let node = snap
        .to_node()
        .unwrap_or_else(|| gsk::ContainerNode::new(&[]).upcast());
    NODES.with(|n| n.borrow_mut().insert(key, node.clone()));
    node
}

/// Desenha um ícone de traço (viewBox 24) em `size`×`size` na origem atual.
pub fn stroke(s: &gtk::Snapshot, d: &'static str, size: f32, color: &gdk::RGBA, width: f32) {
    let k = size / 24.0;
    s.save();
    s.scale(k, k);
    let stroke = gsk::Stroke::new(width);
    stroke.set_line_cap(gsk::LineCap::Round);
    stroke.set_line_join(gsk::LineJoin::Round);
    s.append_stroke(&path(d), &stroke, color);
    s.restore();
}

/// Contornos da pasta (proporção 48×40) com as bordas retas em pixels
/// inteiros: escalar um desenho de 48 unidades (ex.: ×1,33 a 64 px) punha as
/// bordas em meio pixel, e o antisserrilhado as deixava borradas.
fn folder_paths(w: f32) -> (gsk::Path, gsk::Path) {
    let k = w / 48.0;
    let px = |v: f32| (v * k).round();
    let (l, r, top, body, front, bottom) =
        (px(2.0), px(46.0), px(2.0), px(6.0), px(12.0), px(38.0));
    let (tab, slope) = (px(17.0), px(21.0));
    let tr = (body - top).max(1.0); // raio do canto da aba
    let rad = px(4.0).max(1.0);
    let back = format!(
        "M{l} {body}A{tr} {tr} 0 0 1 {} {top}H{tab}L{slope} {body}H{}A{rad} {rad} 0 0 1 {r} {}\
         V{}A{rad} {rad} 0 0 1 {} {bottom}H{}A{rad} {rad} 0 0 1 {l} {}Z",
        l + tr,
        r - rad,
        body + rad,
        bottom - rad,
        r - rad,
        l + rad,
        bottom - rad,
    );
    let front = format!(
        "M{l} {front}H{r}V{}A{rad} {rad} 0 0 1 {} {bottom}H{}A{rad} {rad} 0 0 1 {l} {}Z",
        bottom - rad,
        r - rad,
        l + rad,
        bottom - rad,
    );
    let parse = |d: &str| gsk::Path::parse(d).expect("caminho da pasta");
    (parse(&back), parse(&front))
}

/// Corpo da pasta (camada de trás) com `w` de largura.
pub fn folder_back(w: f32) -> gsk::RenderNode {
    cached(format!("fb{w}"), |s| {
        s.append_fill(
            &folder_paths(w).0,
            gsk::FillRule::Winding,
            &theme::palette().folder_back,
        );
    })
}

/// Frente ("tampa") da pasta, desenhada à parte para poder girar.
pub fn folder_front(w: f32) -> gsk::RenderNode {
    cached(format!("ff{w}"), |s| {
        s.append_fill(
            &folder_paths(w).1,
            gsk::FillRule::Winding,
            &theme::palette().folder_front,
        );
    })
}

/// Pivô (em px, para pasta de largura `w`) da borda de baixo da tampa.
pub fn folder_lid_pivot(w: f32) -> graphene::Point {
    let k = w / 48.0;
    graphene::Point::new((24.0 * k).round(), (38.0 * k).round())
}

pub fn folder_height(w: f32) -> f32 {
    w * 40.0 / 48.0
}

/// Pasta completa (ícones pequenos de lista/colunas).
pub fn folder(s: &gtk::Snapshot, w: f32) {
    s.append_node(folder_back(w));
    s.append_node(folder_front(w));
}

/// Folha de arquivo com selo da extensão. `w` é a largura (proporção 44×56).
pub fn page(widget: &impl IsA<gtk::Widget>, w: f32, badge: &Badge) -> gsk::RenderNode {
    let pal = theme::palette();
    let key = format!("pg{w}{}{}{}", badge.label, badge.color, pal.dark);
    cached(key, |s| {
        // Tudo em pixels inteiros (bordas, linhas, selo e texto), para não
        // borrar em tamanhos que não são múltiplos de 44 px.
        let k = w / 44.0;
        let h = (56.0 * k).round();
        let rect = graphene::Rect::new(0.0, 0.0, w, h);
        let r = |v: f32| graphene::Size::new(v * k, v * k);
        let rr = gsk::RoundedRect::new(rect, r(4.0), r(12.0), r(4.0), r(4.0));
        s.append_outset_shadow(
            &rr,
            &gdk::RGBA::new(0.0, 0.0, 0.0, 0.08),
            0.0,
            k,
            0.0,
            2.0 * k,
        );
        s.push_rounded_clip(&rr);
        s.append_color(&pal.page_bg, &rect);
        s.pop();
        s.append_border(&rr, &[1.0; 4], &[pal.page_border; 4]);
        // Linhas de "texto" na folha (só em tamanhos grandes).
        // Selo: calculado antes para as linhas pararem acima dele.
        let font_px = if w >= 60.0 {
            12.0 * (w / 92.0).max(1.0)
        } else {
            9.0
        };
        let bh = (font_px * 1.25 + 4.0 * k.min(1.5)).round();
        let badge_top = if badge.label.is_empty() {
            h
        } else {
            h - (7.0 * k).round() - bh
        };
        if w >= 60.0 {
            for (i, f) in [1.0f32, 0.7, 0.85, 0.55].iter().enumerate() {
                let lw = ((w - 12.0 * k - 18.0 * k) * f).round();
                let y = (22.0 * k + i as f32 * 9.0 * k).round();
                let lh = (3.0 * k).round().max(2.0);
                if y + lh > badge_top - 3.0 * k {
                    break;
                }
                let lr = graphene::Rect::new((12.0 * k).round(), y, lw, lh);
                s.push_rounded_clip(&gsk::RoundedRect::from_rect(lr, 1.5 * k));
                s.append_color(&pal.page_line, &lr);
                s.pop();
            }
        }
        if !badge.label.is_empty() {
            let inset = (4.0 * k).round();
            let bottom = (7.0 * k).round();
            let br = graphene::Rect::new(inset, h - bottom - bh, w - inset * 2.0, bh);
            s.push_rounded_clip(&gsk::RoundedRect::from_rect(br, 3.0 * k.min(1.4)));
            s.append_color(&theme::rgba(badge.color), &br);
            s.pop();
            let layout = widget.create_pango_layout(Some(&badge.label));
            let mut fd = pango::FontDescription::new();
            if let Some(base) = layout.context().font_description().and_then(|d| d.family()) {
                fd.set_family(&base);
            }
            fd.set_weight(pango::Weight::Semibold);
            fd.set_absolute_size(font_px as f64 * pango::SCALE as f64);
            layout.set_font_description(Some(&fd));
            let (_, lr) = layout.pixel_extents();
            s.save();
            s.translate(&graphene::Point::new(
                (br.x() + (br.width() - lr.width() as f32) / 2.0 - lr.x() as f32).round(),
                (br.y() + (br.height() - lr.height() as f32) / 2.0 - lr.y() as f32).round(),
            ));
            s.append_layout(&layout, &gdk::RGBA::WHITE);
            s.restore();
        }
    })
}

/// Folha pequena (13×16) das listas: a mesma folha da grade em miniatura,
/// com o canto dobrado e uma faixa na cor do tipo.
pub fn mini_file(s: &gtk::Snapshot, x: f32, y: f32, color: &str) {
    let pal = theme::palette();
    let node = cached(format!("mini{color}{}", pal.dark), |s| {
        let rect = graphene::Rect::new(0.0, 0.0, 13.0, 16.0);
        let c = |v: f32| graphene::Size::new(v, v);
        let rr = gsk::RoundedRect::new(rect, c(2.0), c(4.5), c(2.0), c(2.0));
        s.push_rounded_clip(&rr);
        s.append_color(&pal.page_bg, &rect);
        s.pop();
        s.append_border(&rr, &[1.0; 4], &[pal.page_border; 4]);
        let band = graphene::Rect::new(2.0, 10.0, 9.0, 4.0);
        s.push_rounded_clip(&gsk::RoundedRect::from_rect(band, 1.0));
        s.append_color(&theme::rgba(color), &band);
        s.pop();
    });
    s.save();
    s.translate(&graphene::Point::new(x.round(), y.round()));
    s.append_node(&node);
    s.restore();
}

pub struct Badge {
    pub label: String,
    pub color: &'static str,
}

/// Rótulo e cor do selo a partir do nome do arquivo.
pub fn badge_for(name: &str) -> Badge {
    let lower = name.to_lowercase();
    if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        return Badge {
            label: "TGZ".into(),
            color: "#8a6a3a",
        };
    }
    let ext = match lower.rsplit_once('.') {
        Some((stem, e)) if !stem.is_empty() && e.len() <= 8 => e,
        _ => "",
    };
    let color = match ext {
        "pdf" => "#d4483b",
        "md" | "markdown" | "txt" | "rst" | "org" => "#4a5260",
        "zip" | "7z" | "rar" | "xz" | "gz" | "bz2" | "zst" | "tar" | "lz" => "#8a6a3a",
        "sh" | "bash" | "zsh" | "fish" => "#2f8a5e",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "avif" | "heic" | "tif"
        | "tiff" | "ico" | "kra" | "xcf" | "aseprite" => "#7a55c7",
        "ods" | "xls" | "xlsx" | "csv" | "tsv" => "#2e8a3e",
        "odt" | "doc" | "docx" | "rtf" | "epub" => "#2f6fde",
        "odp" | "ppt" | "pptx" | "key" => "#d9772b",
        "toml" | "yaml" | "yml" | "json" | "ini" | "conf" | "cfg" | "xml" | "rs" | "lock" => {
            "#c8643a"
        }
        "py" | "js" | "ts" | "tsx" | "jsx" | "c" | "h" | "cpp" | "hpp" | "go" | "java" | "rb"
        | "lua" | "gd" | "cs" | "kt" | "swift" | "zig" | "html" | "css" | "scss" | "vue" => {
            "#3b6fb6"
        }
        "mp3" | "flac" | "ogg" | "wav" | "m4a" | "opus" | "aac" => "#c2416b",
        "mp4" | "mkv" | "webm" | "avi" | "mov" | "m4v" => "#b5476b",
        _ => "#6b7280",
    };
    let label = match ext {
        "markdown" => "MD".into(),
        "jpeg" => "JPG".into(),
        e if e.len() <= 4 => e.to_uppercase(),
        _ => String::new(),
    };
    Badge { label, color }
}
