//! Barra de progresso fininha que "enche como líquido": a borda do
//! preenchimento ondula. O tick só roda enquanto há uma operação ativa.

use super::Canvas;
use crate::anim::{self, Chan};
use crate::theme;
use gtk::{glib, graphene, gsk, prelude::*};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[derive(Default)]
struct Inner {
    frac: Chan,
    phase: Cell<f32>,
    tick: RefCell<Option<gtk::TickCallbackId>>,
    active: Cell<bool>,
}

#[derive(Clone)]
pub struct LiquidProgress {
    pub canvas: Canvas,
    inner: Rc<Inner>,
}

impl LiquidProgress {
    pub fn new() -> Self {
        let canvas = Canvas::new(0, 4);
        canvas.add_css_class("liquid");
        canvas.set_can_target(false);
        canvas.set_visible(false);
        let inner = Rc::new(Inner::default());
        let i = Rc::downgrade(&inner);
        canvas.set_draw(move |_, s, w, h| {
            let Some(i) = i.upgrade() else { return };
            let f = (i.frac.get() as f32).clamp(0.0, 1.0);
            let fill = w * f;
            if fill <= 0.5 {
                return;
            }
            let pal = theme::palette();
            let b = gsk::PathBuilder::new();
            b.move_to(0.0, h);
            b.line_to(0.0, 0.0);
            b.line_to((fill - 6.0).max(0.0), 0.0);
            // Borda ondulada (onda senoidal vertical na frente do líquido).
            let steps = 8;
            for k in 0..=steps {
                let y = h * k as f32 / steps as f32;
                let x = fill + (i.phase.get() + y * 1.4).sin() * 3.0;
                b.line_to(x, y);
            }
            b.close();
            let mut c = pal.accent;
            s.append_fill(&b.to_path(), gsk::FillRule::Winding, &c);
            // Brilho na superfície.
            c = gtk::gdk::RGBA::new(1.0, 1.0, 1.0, 0.25);
            s.append_color(
                &c,
                &graphene::Rect::new(0.0, 0.0, (fill - 6.0).max(0.0), 1.0),
            );
        });
        Self { canvas, inner }
    }

    /// `Some(f)` atualiza a fração; `None` termina (completa e some).
    pub fn set(&self, frac: Option<f64>) {
        let i = &self.inner;
        match frac {
            Some(f) => {
                if !i.active.replace(true) {
                    i.frac.set(0.0);
                    self.canvas.set_visible(true);
                    self.start_tick();
                }
                i.frac
                    .spring(&self.canvas, &self.canvas.target(), f, anim::SMOOTH);
            }
            None => {
                if !i.active.replace(false) {
                    return;
                }
                i.frac
                    .spring(&self.canvas, &self.canvas.target(), 1.0, anim::SMOOTH);
                let this = self.clone();
                anim::after(380, move || {
                    if !this.inner.active.get() {
                        this.canvas.set_visible(false);
                        if let Some(id) = this.inner.tick.take() {
                            id.remove();
                        }
                    }
                });
            }
        }
    }

    fn start_tick(&self) {
        if self.inner.tick.borrow().is_some() || !anim::enabled() {
            return;
        }
        let i = Rc::downgrade(&self.inner);
        let id = self.canvas.add_tick_callback(move |c, clock| {
            let Some(i) = i.upgrade() else {
                return glib::ControlFlow::Break;
            };
            i.phase.set((clock.frame_time() as f64 / 1e6 * 9.0) as f32);
            c.queue_draw();
            glib::ControlFlow::Continue
        });
        self.inner.tick.replace(Some(id));
    }
}
