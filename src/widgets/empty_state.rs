//! Estados do conteúdo desenhados em código: pasta vazia (bolinha de feno
//! rolando, pausa quando a janela perde o foco), sem permissão (cadeado que
//! treme) e busca sem resultados (lupa que balança).

use super::Canvas;
use crate::anim::{self, Chan};
use crate::i18n::tr;
use crate::icons;
use crate::theme;
use gtk::{glib, graphene, gsk, prelude::*};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum State {
    #[default]
    None,
    Empty,
    NoAccess,
    NoResults,
}

#[derive(Default)]
struct Inner {
    state: Cell<State>,
    t: Cell<f64>,
    last: Cell<i64>,
    tick: RefCell<Option<gtk::TickCallbackId>>,
    wobble: Chan,
    weed: RefCell<Option<gsk::Path>>,
}

#[derive(Clone)]
pub struct EmptyState {
    pub canvas: Canvas,
    inner: Rc<Inner>,
}

impl EmptyState {
    pub fn new() -> Self {
        let canvas = Canvas::new(0, 0);
        canvas.set_can_target(false);
        canvas.add_css_class("empty-state");
        let inner = Rc::new(Inner::default());
        let i = Rc::downgrade(&inner);
        canvas.set_draw(move |c, s, w, h| {
            if let Some(i) = i.upgrade() {
                draw(&i, c, s, w, h);
            }
        });
        let this = Self { canvas, inner };
        let t = this.clone();
        this.canvas.connect_map(move |_| t.sync_tick());
        let t = this.clone();
        this.canvas.connect_unmap(move |_| t.sync_tick());
        this
    }

    pub fn state(&self) -> State {
        self.inner.state.get()
    }

    pub fn set(&self, state: State) {
        let prev = self.inner.state.replace(state);
        self.canvas.set_visible(state != State::None);
        if state != prev && matches!(state, State::NoAccess | State::NoResults) {
            self.inner.wobble.tween(
                &self.canvas,
                &self.canvas.target(),
                0.0,
                1.0,
                650,
                adw::Easing::Linear,
            );
        }
        self.sync_tick();
        self.canvas.queue_draw();
    }

    /// Liga/desliga a animação (chamar também quando o foco da janela muda).
    pub fn sync_tick(&self) {
        let active = self
            .canvas
            .root()
            .and_downcast::<gtk::Window>()
            .is_some_and(|w| w.is_active());
        let run = self.inner.state.get() == State::Empty
            && self.canvas.is_mapped()
            && active
            && anim::enabled();
        let mut tick = self.inner.tick.borrow_mut();
        match (run, tick.is_some()) {
            (true, false) => {
                self.inner.last.set(0);
                let i = Rc::downgrade(&self.inner);
                *tick = Some(self.canvas.add_tick_callback(move |c, clock| {
                    let Some(i) = i.upgrade() else {
                        return glib::ControlFlow::Break;
                    };
                    let now = clock.frame_time();
                    let last = i.last.replace(now);
                    if last != 0 {
                        i.t.set(i.t.get() + ((now - last) as f64 / 1e6).min(0.05));
                    }
                    c.queue_draw();
                    glib::ControlFlow::Continue
                }));
            }
            (false, true) => {
                if let Some(id) = tick.take() {
                    id.remove();
                }
            }
            _ => {}
        }
    }
}

fn tumbleweed() -> gsk::Path {
    // Rabiscos circulares deterministas formando uma bola de feno (raio 22).
    let b = gsk::PathBuilder::new();
    let mut seed = 7u32;
    let mut rnd = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed % 1000) as f32 / 1000.0
    };
    for i in 0..9 {
        let a0 = i as f32 * 0.7;
        let r = 10.0 + rnd() * 12.0;
        let squash = 0.45 + rnd() * 0.55;
        let steps = 18;
        for k in 0..=steps {
            let a = a0 + k as f32 / steps as f32 * std::f32::consts::TAU * 0.92;
            let (x, y) = (a.cos() * r, a.sin() * r * squash);
            let (cs, sn) = (a0.cos(), a0.sin());
            let p = graphene::Point::new(x * cs - y * sn, x * sn + y * cs);
            if k == 0 {
                b.move_to(p.x(), p.y());
            } else {
                b.line_to(p.x(), p.y());
            }
        }
    }
    b.add_circle(&graphene::Point::new(0.0, 0.0), 21.0);
    b.to_path()
}

fn text(c: &Canvas, s: &gtk::Snapshot, msg: &str, cx: f32, y: f32, bold: bool) {
    let layout = c.create_pango_layout(Some(msg));
    if bold {
        let attrs = gtk::pango::AttrList::new();
        attrs.insert(gtk::pango::AttrInt::new_weight(
            gtk::pango::Weight::Semibold,
        ));
        layout.set_attributes(Some(&attrs));
    }
    let (_, lr) = layout.pixel_extents();
    s.save();
    s.translate(&graphene::Point::new(
        (cx - lr.width() as f32 / 2.0).round(),
        y,
    ));
    let pal = theme::palette();
    s.append_layout(&layout, if bold { &pal.text } else { &pal.sub });
    s.restore();
}

fn draw(i: &Inner, c: &Canvas, s: &gtk::Snapshot, w: f32, h: f32) {
    let pal = theme::palette();
    let cx = w / 2.0;
    let cy = h / 2.0 - 30.0;
    let wob = i.wobble.get() as f32;
    let wobble = if wob > 0.0 && wob < 1.0 {
        (1.0 - wob) * (wob * std::f32::consts::PI * 7.0).sin()
    } else {
        0.0
    };
    match i.state.get() {
        State::None => {}
        State::Empty => {
            let t = i.t.get() as f32;
            let range = (w * 0.28).min(160.0);
            let x = cx + (t * 0.55).sin() * range;
            let rot = (t * 0.55).sin() * range / 22.0 * 57.3;
            let bounce = ((t * 3.3).sin().abs()) * 7.0;
            let ground = cy + 34.0;
            // chão e sombra
            let gl = graphene::Rect::new(cx - range - 50.0, ground, (range + 50.0) * 2.0, 1.0);
            let mut gc = pal.divider;
            gc.set_alpha(1.0);
            s.append_color(&gc, &gl);
            let sh = graphene::Rect::new(x - 18.0 + bounce, ground - 3.0, 36.0 - bounce * 2.0, 4.0);
            s.push_rounded_clip(&gsk::RoundedRect::from_rect(sh, 2.0));
            s.append_color(&gtk::gdk::RGBA::new(0.0, 0.0, 0.0, 0.08), &sh);
            s.pop();
            let path = i.weed.borrow_mut().get_or_insert_with(tumbleweed).clone();
            s.save();
            s.translate(&graphene::Point::new(x, ground - 22.0 - bounce));
            s.rotate(rot);
            let stroke = gsk::Stroke::new(1.6);
            stroke.set_line_cap(gsk::LineCap::Round);
            s.append_stroke(
                &path,
                &stroke,
                &theme::rgba(if pal.dark { "#b89a63" } else { "#a8874e" }),
            );
            s.restore();
            text(c, s, tr("Tão vazio que dá eco"), cx, ground + 22.0, true);
        }
        State::NoAccess => {
            s.save();
            s.translate(&graphene::Point::new(cx - 24.0 + wobble * 10.0, cy - 24.0));
            icons::stroke(s, icons::LOCK, 48.0, &pal.sub, 1.8);
            s.restore();
            text(
                c,
                s,
                tr("Sem permissão para abrir esta pasta"),
                cx,
                cy + 40.0,
                true,
            );
        }
        State::NoResults => {
            s.save();
            s.translate(&graphene::Point::new(cx, cy));
            s.rotate(wobble * 22.0);
            s.translate(&graphene::Point::new(-24.0, -24.0));
            icons::stroke(s, icons::SEARCH, 48.0, &pal.sub, 1.8);
            s.restore();
            text(c, s, tr("Nada por aqui… ainda"), cx, cy + 40.0, true);
        }
    }
}
