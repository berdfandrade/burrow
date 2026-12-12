//! Widget de um arquivo nas visualizações (grade, lista e colunas), com
//! `snapshot()` próprio. Todas as animações dos itens vivem aqui e usam só
//! transform e opacidade: pasta que respira, entrada em cascata, FLIP,
//! brotar, pulinho de seleção, pirueta, placa de aeroporto, selo "+1".

use crate::anim::{self, Chan};
use crate::icons;
use crate::model::{thumbnails, FileItem};
use crate::theme;
use gtk::{gdk, glib, graphene, gsk, pango, prelude::*, subclass::prelude::*};
use std::cell::{Cell, OnceCell, RefCell};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Mode {
    #[default]
    Grid,
    Row,
    Column,
}

// Geometria da grade no zoom 100% (do design): célula 112, caixa do ícone
// 76×66, pasta de 64 px. O zoom (Ctrl+scroll) escala a caixa e a célula;
// o rótulo mantém o tamanho da fonte.
const BOX_W: f32 = 76.0;
const BOX_H: f32 = 66.0;
const BOX_TOP: f32 = 6.0;
const FOLDER_W: f32 = 64.0;
const PAGE_W: f32 = 44.0;

pub const ZOOM_LEVELS: [f32; 6] = [0.75, 1.0, 1.25, 1.5, 2.0, 2.5];

struct Geo {
    w: f32,
    h: f32,
    box_w: f32,
    box_h: f32,
    label_y: f32,
    label_w: f32,
}

fn geo() -> Geo {
    let z = zoom();
    let (box_w, box_h) = ((BOX_W * z).round(), (BOX_H * z).round());
    let w = box_w + 36.0;
    let label_y = BOX_TOP + box_h + 8.0;
    Geo {
        w,
        h: label_y + 48.0,
        box_w,
        box_h,
        label_y,
        label_w: w - 8.0,
    }
}

thread_local! {
    static LIVE: RefCell<Vec<glib::WeakRef<FileTile>>> = const { RefCell::new(Vec::new()) };
    /// Até quando (ms) itens recém-vinculados entram em cascata.
    static ENTRANCE_UNTIL: Cell<i64> = const { Cell::new(0) };
    static ZOOM: Cell<f32> = const { Cell::new(1.0) };
}

/// Largura de uma célula da grade no zoom atual.
pub fn grid_cell_width() -> f32 {
    geo().w
}

pub fn zoom() -> f32 {
    ZOOM.with(Cell::get)
}

/// Muda o zoom da grade; redimensiona os tiles vivos e pede miniaturas
/// maiores se preciso. Devolve `false` se nada mudou.
pub fn set_zoom(z: f32) -> bool {
    let z = ZOOM_LEVELS
        .iter()
        .copied()
        .min_by(|a, b| (a - z).abs().total_cmp(&(b - z).abs()))
        .unwrap_or(1.0);
    if (ZOOM.with(|c| c.replace(z)) - z).abs() < 1e-3 {
        return false;
    }
    LIVE.with(|l| {
        for t in l.borrow().iter().filter_map(|w| w.upgrade()) {
            if t.mode() != Mode::Grid {
                continue;
            }
            t.imp().layout.replace(None);
            t.queue_resize();
            if let Some(item) = t.item() {
                let want = t.thumb_size();
                if item
                    .thumb()
                    .is_some_and(|tex| tex.width().max(tex.height()) < want)
                {
                    item.set_thumb_state(crate::model::file_item::THUMB_NONE);
                }
                thumbnails::request(&item, want);
            }
        }
    });
    true
}

/// Fonte ou tamanho do texto mudou: refaz os layouts cacheados.
pub fn text_changed() {
    for t in LIVE.with(|l| {
        l.borrow()
            .iter()
            .filter_map(|w| w.upgrade())
            .collect::<Vec<_>>()
    }) {
        t.imp().layout.replace(None);
        t.queue_resize();
    }
}

/// Liga a cascata de entrada para os próximos binds (ao abrir uma pasta).
pub fn arm_entrance() {
    ENTRANCE_UNTIL.with(|e| e.set(anim::now_ms() + 450));
}

/// Tiles vivos que estão vinculados a algum item e visíveis.
pub fn live_tiles() -> Vec<FileTile> {
    LIVE.with(|l| {
        let mut l = l.borrow_mut();
        l.retain(|w| w.upgrade().is_some());
        l.iter()
            .filter_map(|w| w.upgrade())
            .filter(|t| t.is_mapped() && t.imp().item.borrow().is_some())
            .collect()
    })
}

pub fn tile_for(item: &FileItem) -> Option<FileTile> {
    live_tiles()
        .into_iter()
        .find(|t| t.imp().item.borrow().as_ref() == Some(item))
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct FileTile {
        pub mode: Cell<Mode>,
        pub item: RefCell<Option<FileItem>>,
        pub changed_id: RefCell<Option<glib::SignalHandlerId>>,
        pub layout: RefCell<Option<pango::Layout>>,
        pub selected: Cell<bool>,
        pub drop_hover: Cell<bool>,
        pub gen: Cell<u32>,
        pub target: OnceCell<adw::AnimationTarget>,
        pub hover: Chan,
        pub lid: Chan,
        pub enter: Chan,
        pub sprout: Chan,
        pub hop: Chan,
        pub spin: Chan,
        pub flap: Chan,
        pub pop: Chan,
        pub shake: Chan,
        pub flight: Chan,
        pub flip_from: Cell<(f32, f32, f32)>,
        pub badge: RefCell<Option<(String, i64)>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for FileTile {
        const NAME: &'static str = "BurrowFileTile";
        type Type = super::FileTile;
        type ParentType = gtk::Widget;

        fn new() -> Self {
            Self {
                enter: Chan::new(1.0),
                sprout: Chan::new(1.0),
                flap: Chan::new(1.0),
                ..Default::default()
            }
        }
    }

    impl ObjectImpl for FileTile {
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            obj.add_css_class("tile");
            LIVE.with(|l| l.borrow_mut().push(obj.downgrade()));

            let motion = gtk::EventControllerMotion::new();
            let w = obj.downgrade();
            motion.connect_enter(move |_, _, _| {
                if let Some(t) = w.upgrade() {
                    t.set_hover(true);
                }
            });
            let w = obj.downgrade();
            motion.connect_leave(move |_| {
                if let Some(t) = w.upgrade() {
                    t.set_hover(false);
                }
            });
            obj.add_controller(motion);

            // Tooltip sob demanda: `set_tooltip_text` no bind consultaria a
            // posição do ponteiro no servidor X a cada item reciclado.
            obj.set_has_tooltip(true);
            obj.connect_query_tooltip(|t, _, _, _, tip| {
                let grid = t.mode() == Mode::Grid;
                match t.item() {
                    Some(item) if grid => {
                        tip.set_text(Some(&item.name()));
                        true
                    }
                    _ => false,
                }
            });
        }
    }

    impl WidgetImpl for FileTile {
        fn measure(&self, o: gtk::Orientation, _for: i32) -> (i32, i32, i32, i32) {
            let horiz = o == gtk::Orientation::Horizontal;
            match (self.mode.get(), horiz) {
                (Mode::Grid, true) => {
                    let w = geo().w as i32;
                    (w, w, -1, -1)
                }
                (Mode::Grid, false) => {
                    let h = geo().h as i32;
                    (h, h, -1, -1)
                }
                (_, true) => (40, 220, -1, -1),
                (Mode::Row, false) => (24, 24, -1, -1),
                (_, false) => (26, 26, -1, -1),
            }
        }

        fn size_allocate(&self, _w: i32, _h: i32, _b: i32) {
            if self.mode.get() != Mode::Grid {
                self.layout.replace(None);
            }
        }

        fn snapshot(&self, s: &gtk::Snapshot) {
            self.obj().draw(s);
        }
    }
}

glib::wrapper! {
    pub struct FileTile(ObjectSubclass<imp::FileTile>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl FileTile {
    pub fn new(mode: Mode) -> Self {
        let t: Self = glib::Object::new();
        t.imp().mode.set(mode);
        t
    }

    fn target(&self) -> adw::AnimationTarget {
        self.imp()
            .target
            .get_or_init(|| anim::redraw_target(self))
            .clone()
    }

    pub fn mode(&self) -> Mode {
        self.imp().mode.get()
    }

    pub fn item(&self) -> Option<FileItem> {
        self.imp().item.borrow().clone()
    }

    pub fn bind(&self, item: &FileItem, position: u32) {
        let imp = self.imp();
        self.unbind();
        imp.gen.set(imp.gen.get().wrapping_add(1));
        let w = self.downgrade();
        let id = item.connect_changed(move |_| {
            if let Some(t) = w.upgrade() {
                t.imp().layout.replace(None);
                t.queue_draw();
            }
        });
        imp.changed_id.replace(Some(id));
        imp.item.replace(Some(item.clone()));
        imp.layout.replace(None);

        // Reinicia os canais para não herdar estado de outro item reciclado.
        for c in [
            &imp.hover,
            &imp.lid,
            &imp.hop,
            &imp.spin,
            &imp.pop,
            &imp.shake,
            &imp.flight,
        ] {
            c.set(0.0);
        }
        for c in [&imp.enter, &imp.sprout, &imp.flap] {
            c.set(1.0);
        }

        if self.mode() == Mode::Grid {
            thumbnails::request(item, self.thumb_size());
        }
        if item.type_is_generic() {
            let item = item.clone();
            glib::spawn_future_local(async move {
                item.resolve_type().await;
            });
        }

        match item.take_birth() {
            1 => {
                imp.sprout.set(0.0);
                imp.sprout.spring(self, &self.target(), 1.0, anim::JELLY);
            }
            2 => self.play_entrance(0),
            3 => self.flap(),
            _ => {
                if position < 30 && ENTRANCE_UNTIL.with(Cell::get) > anim::now_ms() {
                    self.play_entrance(position * 12);
                }
            }
        }
        self.queue_draw();
    }

    pub fn unbind(&self) {
        let imp = self.imp();
        if let Some(item) = imp.item.take() {
            if let Some(id) = imp.changed_id.take() {
                item.disconnect(id);
            }
            thumbnails::cancel(&item);
        }
        imp.badge.replace(None);
    }

    pub fn set_selected(&self, on: bool) {
        let imp = self.imp();
        if imp.selected.replace(on) != on {
            if on && self.mode() == Mode::Grid {
                imp.hop.kick(self, &self.target(), 46.0, anim::BOUNCY);
            }
            self.queue_draw();
        }
    }

    fn is_folder(&self) -> bool {
        self.item().is_some_and(|i| i.is_dir())
    }

    fn set_hover(&self, on: bool) {
        if self.mode() == Mode::Grid && self.is_folder() {
            self.imp().hover.spring(
                self,
                &self.target(),
                if on { 1.0 } else { 0.0 },
                anim::BOUNCY,
            );
        }
    }

    /// Um arquivo arrastado está sobre esta pasta: abre a tampa e pulsa.
    pub fn set_drop_hover(&self, on: bool) {
        let imp = self.imp();
        if imp.drop_hover.replace(on) == on {
            return;
        }
        imp.lid.spring(
            self,
            &self.target(),
            if on { 1.0 } else { 0.0 },
            anim::BOUNCY,
        );
        if on {
            imp.pop.kick(self, &self.target(), 3.0, anim::BOUNCY);
        }
    }

    pub fn play_entrance(&self, delay: u32) {
        let imp = self.imp();
        imp.enter.set(0.0);
        let gen = imp.gen.get();
        let w = self.downgrade();
        anim::after(delay, move || {
            if let Some(t) = w.upgrade() {
                if t.imp().gen.get() == gen {
                    t.imp().enter.spring(&t, &t.target(), 1.0, anim::BOUNCY);
                }
            }
        });
    }

    /// Deslocamento que o FLIP em curso aplica agora (para emendar outro).
    pub fn visual_offset(&self) -> (f32, f32) {
        let imp = self.imp();
        let f = imp.flight.get() as f32;
        let (dx, dy, _) = imp.flip_from.get();
        (dx * f, dy * f)
    }

    /// FLIP: começa deslocado (dx, dy) com escala `sc` e voa até o lugar.
    pub fn fly_from(&self, dx: f32, dy: f32, sc: f32) {
        let imp = self.imp();
        imp.flip_from.set((dx, dy, sc));
        imp.flight.set(1.0);
        imp.flight.spring(self, &self.target(), 0.0, anim::SMOOTH);
    }

    pub fn spin(&self) {
        self.imp().spin.tween(
            self,
            &self.target(),
            0.0,
            1.0,
            750,
            adw::Easing::EaseInOutCubic,
        );
    }

    /// Letras viram em sequência, como placa de aeroporto.
    pub fn flap(&self) {
        let n = self
            .item()
            .map(|i| i.with_name(|s| s.chars().count()))
            .unwrap_or(0) as u32;
        let ms = (n.min(40) * 35 + 280).max(320);
        self.imp()
            .flap
            .tween(self, &self.target(), 0.0, 1.0, ms, adw::Easing::Linear);
    }

    pub fn shake(&self) {
        self.imp()
            .shake
            .tween(self, &self.target(), 0.0, 1.0, 450, adw::Easing::Linear);
    }

    /// A pasta pula e mostra um selo (ex.: "+1") por 1 s.
    pub fn bounce_badge(&self, text: &str) {
        let imp = self.imp();
        imp.pop.kick(self, &self.target(), 5.0, anim::BOUNCY);
        imp.badge
            .replace(Some((text.to_owned(), anim::now_ms() + 1000)));
        let w = self.downgrade();
        anim::after(1010, move || {
            if let Some(t) = w.upgrade() {
                t.queue_draw();
            }
        });
        self.queue_draw();
    }

    /// Lado (px de dispositivo) das miniaturas para o zoom atual.
    fn thumb_size(&self) -> i32 {
        (FOLDER_W * zoom()).round() as i32 * self.scale_factor()
    }

    /// Área do rótulo (para ancorar o campo de renomear).
    pub fn label_rect(&self) -> graphene::Rect {
        let (w, h) = (self.width() as f32, self.height() as f32);
        match self.mode() {
            Mode::Grid => graphene::Rect::new(0.0, geo().label_y, w, 18.0),
            _ => graphene::Rect::new(26.0, 0.0, (w - 26.0).max(10.0), h),
        }
    }

    /// Retângulo do ícone, em coordenadas do próprio tile.
    pub fn icon_rect(&self) -> graphene::Rect {
        let w = self.width() as f32;
        let h = self.height() as f32;
        match self.mode() {
            Mode::Grid => {
                let g = geo();
                graphene::Rect::new(((w - g.box_w) / 2.0).round(), BOX_TOP, g.box_w, g.box_h)
            }
            _ => graphene::Rect::new(0.0, (h - 16.0) / 2.0, 18.0, 16.0),
        }
    }

    /// Ícone atual gravado como render node (para voos e partículas).
    pub fn icon_node(&self) -> Option<gsk::RenderNode> {
        let item = self.item()?;
        let s = gtk::Snapshot::new();
        let r = self.icon_rect();
        self.draw_icon(
            &s,
            &item,
            graphene::Rect::new(0.0, 0.0, r.width(), r.height()),
            0.0,
            0.0,
        );
        s.to_node()
    }

    // ---------------------------------------------------------------- desenho

    fn draw(&self, s: &gtk::Snapshot) {
        let Some(item) = self.item() else { return };
        let imp = self.imp();
        let w = self.width() as f32;
        let h = self.height() as f32;
        let icon = self.icon_rect();
        let (cx, cy) = (
            icon.x() + icon.width() / 2.0,
            icon.y() + icon.height() / 2.0,
        );

        s.save();
        // FLIP (troca de visualização)
        let f = imp.flight.get() as f32;
        if f.abs() > 1e-3 {
            let (dx, dy, sc) = imp.flip_from.get();
            s.translate(&graphene::Point::new(dx * f, dy * f));
            let k = anim::lerp(1.0, sc, f);
            scale_around(s, cx, cy, k, k);
        }
        // Tremida ("não-não")
        let sh = imp.shake.get() as f32;
        if sh > 0.0 && sh < 1.0 {
            let x = (sh * std::f32::consts::PI * 6.0).sin() * (1.0 - sh) * 6.0;
            s.translate(&graphene::Point::new(x, 0.0));
        }
        // Entrada em cascata (escala 0.85→1 com overshoot + fade)
        let e = imp.enter.get() as f32;
        let fade = e < 0.999;
        if fade {
            s.push_opacity((e * 1.4).clamp(0.0, 1.0) as f64);
            let k = 0.85 + 0.15 * e;
            scale_around(s, cx, cy, k, k);
        }
        // Pulinho de seleção
        let hop = imp.hop.get() as f32;
        if hop.abs() > 0.01 {
            s.translate(&graphene::Point::new(0.0, -hop));
        }
        // Pirueta (Konami)
        let spin = imp.spin.get() as f32;
        if spin > 0.0 && spin < 1.0 {
            s.translate(&graphene::Point::new(cx, cy));
            s.rotate(spin * 360.0);
            s.translate(&graphene::Point::new(-cx, -cy));
        }

        match self.mode() {
            Mode::Grid => self.draw_grid(s, &item, w, icon),
            m => self.draw_row(s, &item, w, h, m == Mode::Column),
        }

        if fade {
            s.pop();
        }
        s.restore();
    }

    fn draw_grid(&self, s: &gtk::Snapshot, item: &FileItem, w: f32, bx: graphene::Rect) {
        let imp = self.imp();
        let pal = theme::palette();
        let sel = imp.selected.get();
        if sel {
            let rr = gsk::RoundedRect::from_rect(bx, 8.0);
            s.push_rounded_clip(&rr);
            s.append_color(&pal.tile_sel, &bx);
            s.pop();
        }

        // Ícone, com pulo/escala de "pop" e brotar (escala Y ancorada embaixo)
        let pop = imp.pop.get() as f32;
        let sprout = imp.sprout.get() as f32;
        s.save();
        let (cx, bottom) = (bx.x() + bx.width() / 2.0, bx.y() + bx.height() - 4.0);
        if pop.abs() > 1e-3 {
            let k = 1.0 + pop * 0.06;
            scale_around(s, cx, bottom, k, k);
        }
        if sprout < 0.999 {
            scale_around(s, cx, bottom, 1.0 + (1.0 - sprout) * 0.15, sprout.max(0.0));
        }
        self.draw_icon(s, item, bx, imp.hover.get() as f32, imp.lid.get() as f32);
        s.restore();

        // Selo "+N"
        if let Some((text, until)) = imp.badge.borrow().as_ref() {
            if anim::now_ms() < *until {
                self.draw_badge(s, text, bx.x() + bx.width() - 8.0, bx.y() + 2.0);
            }
        }

        // Rótulo em pílula
        let layout = self.grid_layout(item);
        let (_, lr) = layout.pixel_extents();
        let g = geo();
        let x0 = ((w - g.label_w) / 2.0 + 6.0).round();
        let color = if sel { gdk::RGBA::WHITE } else { self.color() };
        if sel {
            let pill = graphene::Rect::new(
                x0 + lr.x() as f32 - 6.0,
                g.label_y + lr.y() as f32 - 1.0,
                lr.width() as f32 + 12.0,
                lr.height() as f32 + 2.0,
            );
            s.push_rounded_clip(&gsk::RoundedRect::from_rect(pill, 4.0));
            s.append_color(&pal.accent, &pill);
            s.pop();
        }
        s.save();
        s.translate(&graphene::Point::new(x0, g.label_y));
        self.draw_text(s, &layout, &color);
        s.restore();

        if let Some(tc) = theme::tag_color(item.tag()) {
            let y = g.label_y + lr.height() as f32 + 4.0;
            dot(s, w / 2.0, y + 3.5, 3.5, &tc);
        }
    }

    fn draw_row(&self, s: &gtk::Snapshot, item: &FileItem, w: f32, h: f32, column: bool) {
        let color = self.color();
        if item.is_dir() {
            s.save();
            s.translate(&graphene::Point::new(0.0, ((h - 15.0) / 2.0).round()));
            icons::folder(s, 18.0);
            s.restore();
        } else {
            icons::mini_file(
                s,
                2.0,
                ((h - 16.0) / 2.0).round(),
                icons::badge_for(&item.name()).color,
            );
        }
        let text_x = 26.0;
        let right = if column && item.is_dir() { 16.0 } else { 0.0 };
        let tag = theme::tag_color(item.tag());
        let tag_w = if tag.is_some() { 14.0 } else { 0.0 };
        let avail = (w - text_x - right - tag_w).max(10.0);
        let layout = {
            let mut l = self.imp().layout.borrow_mut();
            l.get_or_insert_with(|| {
                let layout = self.create_pango_layout(Some(&item.name()));
                layout.set_ellipsize(pango::EllipsizeMode::End);
                layout.set_single_paragraph_mode(true);
                layout
            })
            .clone()
        };
        layout.set_width((avail * pango::SCALE as f32) as i32);
        let (_, lr) = layout.pixel_extents();
        s.save();
        s.translate(&graphene::Point::new(
            text_x,
            ((h - lr.height() as f32) / 2.0).round(),
        ));
        self.draw_text(s, &layout, &color);
        s.restore();
        if let Some(tc) = tag {
            dot(s, text_x + lr.width() as f32 + 9.0, h / 2.0, 3.5, &tc);
        }
        if column && item.is_dir() {
            s.save();
            s.translate(&graphene::Point::new(w - 13.0, (h - 10.0) / 2.0));
            let mut c = color;
            c.set_alpha(c.alpha() * 0.7);
            icons::stroke(s, icons::CHEVRON, 10.0, &c, 2.4);
            s.restore();
        }
    }

    fn grid_layout(&self, item: &FileItem) -> pango::Layout {
        let mut l = self.imp().layout.borrow_mut();
        l.get_or_insert_with(|| {
            let layout = self.create_pango_layout(Some(&item.name()));
            layout.set_width(((geo().label_w - 12.0) * pango::SCALE as f32) as i32);
            layout.set_wrap(pango::WrapMode::WordChar);
            layout.set_height(-2);
            layout.set_ellipsize(pango::EllipsizeMode::Middle);
            layout.set_alignment(pango::Alignment::Center);
            layout
        })
        .clone()
    }

    /// Texto normal, ou com as letras virando em sequência (renomear).
    fn draw_text(&self, s: &gtk::Snapshot, layout: &pango::Layout, color: &gdk::RGBA) {
        let t = self.imp().flap.get() as f32;
        if t >= 1.0 || t <= 0.0 {
            s.append_layout(layout, color);
            return;
        }
        let text = layout.text();
        let total_ms = (text.chars().count().min(40) as f32 * 35.0 + 280.0).max(320.0);
        let now = t * total_ms;
        for (i, (idx, _)) in text.char_indices().enumerate() {
            let r = layout.index_to_pos(idx as i32);
            let k = pango::SCALE as f32;
            let rect = graphene::Rect::new(
                r.x() as f32 / k,
                r.y() as f32 / k,
                (r.width() as f32 / k).abs().max(1.0),
                r.height() as f32 / k,
            );
            let p = ((now - i as f32 * 35.0) / 250.0).clamp(0.0, 1.0);
            let sy = (p * std::f32::consts::PI).cos().abs().max(0.04);
            s.push_clip(&rect);
            s.save();
            let my = rect.y() + rect.height() / 2.0;
            s.translate(&graphene::Point::new(0.0, my));
            s.scale(1.0, sy);
            s.translate(&graphene::Point::new(0.0, -my));
            let mut c = *color;
            if p > 0.0 && p < 1.0 {
                c.set_alpha(c.alpha() * (0.55 + 0.45 * sy));
            }
            s.append_layout(layout, &c);
            s.restore();
            s.pop();
        }
    }

    fn draw_badge(&self, s: &gtk::Snapshot, text: &str, x: f32, y: f32) {
        let layout = self.create_pango_layout(Some(text));
        let (_, lr) = layout.pixel_extents();
        let w = lr.width() as f32 + 10.0;
        let h = lr.height() as f32 + 2.0;
        let r = graphene::Rect::new(x - w / 2.0, y, w, h);
        s.push_rounded_clip(&gsk::RoundedRect::from_rect(r, h / 2.0));
        s.append_color(&theme::palette().accent, &r);
        s.pop();
        s.save();
        s.translate(&graphene::Point::new(r.x() + 5.0, y + 1.0));
        s.append_layout(&layout, &gdk::RGBA::WHITE);
        s.restore();
    }

    /// Desenha o ícone (pasta, miniatura ou folha) centralizado em `bx`.
    fn draw_icon(
        &self,
        s: &gtk::Snapshot,
        item: &FileItem,
        bx: graphene::Rect,
        hover: f32,
        lid: f32,
    ) {
        let cx = bx.x() + bx.width() / 2.0;
        let cy = bx.y() + bx.height() / 2.0;
        if item.is_dir() {
            let fw = (FOLDER_W * bx.width() / BOX_W).round();
            let fh = icons::folder_height(fw);
            s.save();
            s.translate(&graphene::Point::new(
                (cx - fw / 2.0).round(),
                (cy - fh / 2.0 - hover * 2.0).round(),
            ));
            s.append_node(icons::folder_back(fw));
            let angle = hover * 16.0 + lid * 34.0;
            if angle.abs() > 0.05 {
                let p = icons::folder_lid_pivot(fw);
                s.save();
                s.translate(&p);
                s.perspective(180.0);
                s.rotate_3d(-angle, &graphene::Vec3::x_axis());
                s.translate(&graphene::Point::new(-p.x(), -p.y()));
                s.append_node(icons::folder_front(fw));
                s.restore();
            } else {
                s.append_node(icons::folder_front(fw));
            }
            s.restore();
            return;
        }
        if let Some(tex) = item.thumb() {
            let (tw, th) = (tex.width() as f32, tex.height() as f32);
            let max_w = bx.width() - 12.0;
            let max_h = bx.height() - 6.0;
            let k = (max_w / tw).min(max_h / th);
            let (w, h) = ((tw * k).round(), (th * k).round());
            let r = graphene::Rect::new((cx - w / 2.0).round(), (cy - h / 2.0).round(), w, h);
            let rr = gsk::RoundedRect::from_rect(r, 3.0);
            s.append_outset_shadow(
                &rr,
                &gdk::RGBA::new(0.0, 0.0, 0.0, 0.18),
                0.0,
                1.0,
                0.0,
                3.0,
            );
            s.push_rounded_clip(&rr);
            s.append_texture(&tex, &r);
            s.pop();
            return;
        }
        let pw = (PAGE_W * bx.width() / BOX_W).round();
        let ph = pw * 56.0 / 44.0;
        s.save();
        s.translate(&graphene::Point::new(
            (cx - pw / 2.0).round(),
            (cy - ph / 2.0).round(),
        ));
        let badge = icons::badge_for(&item.name());
        s.append_node(icons::page(self, pw, &badge));
        s.restore();
    }
}

fn scale_around(s: &gtk::Snapshot, x: f32, y: f32, kx: f32, ky: f32) {
    s.translate(&graphene::Point::new(x, y));
    s.scale(kx, ky);
    s.translate(&graphene::Point::new(-x, -y));
}

pub fn dot(s: &gtk::Snapshot, x: f32, y: f32, r: f32, color: &gdk::RGBA) {
    let rect = graphene::Rect::new(x - r, y - r, r * 2.0, r * 2.0);
    s.push_rounded_clip(&gsk::RoundedRect::from_rect(rect, r));
    s.append_color(color, &rect);
    s.pop();
}
