//! Avisos do conteúdo desenhados em código: sem permissão (cadeado que
//! treme) e busca sem resultados (lupa que balança). Pasta vazia fica em
//! branco, como no Finder.

use super::Canvas;
use crate::anim::Chan;
use crate::i18n::tr;
use crate::icons;
use crate::theme;
use gtk::{graphene, prelude::*};
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum State {
    #[default]
    None,
    NoAccess,
    NoResults,
}

#[derive(Default)]
struct Inner {
    state: Cell<State>,
    wobble: Chan,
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
        Self { canvas, inner }
    }

    pub fn state(&self) -> State {
        self.inner.state.get()
    }

    pub fn set(&self, state: State) {
        let prev = self.inner.state.replace(state);
        self.canvas.set_visible(state != State::None);
        if state != prev && state != State::None {
            self.inner.wobble.tween(
                &self.canvas,
                &self.canvas.target(),
                0.0,
                1.0,
                650,
                adw::Easing::Linear,
            );
        }
        self.canvas.queue_draw();
    }
}

fn text(c: &Canvas, s: &gtk::Snapshot, msg: &str, cx: f32, y: f32) {
    let layout = c.create_pango_layout(Some(msg));
    let attrs = gtk::pango::AttrList::new();
    attrs.insert(gtk::pango::AttrInt::new_weight(
        gtk::pango::Weight::Semibold,
    ));
    layout.set_attributes(Some(&attrs));
    let (_, lr) = layout.pixel_extents();
    s.save();
    s.translate(&graphene::Point::new(
        (cx - lr.width() as f32 / 2.0).round(),
        y.round(),
    ));
    s.append_layout(&layout, &theme::palette().text);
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
            );
        }
        State::NoResults => {
            s.save();
            s.translate(&graphene::Point::new(cx, cy));
            s.rotate(wobble * 22.0);
            s.translate(&graphene::Point::new(-24.0, -24.0));
            icons::stroke(s, icons::SEARCH, 48.0, &pal.sub, 1.8);
            s.restore();
            text(c, s, tr("Nada por aqui… ainda"), cx, cy + 40.0);
        }
    }
}
