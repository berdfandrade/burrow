//! Camada de efeitos: um único widget (sobre a janela inteira) que desenha
//! todas as partículas e voos num só `snapshot()`. O tick só fica ligado
//! enquanto há algo vivo.

use super::{enabled, lerp};
use crate::widgets::Canvas;
use gtk::{gdk, glib, graphene, gsk, prelude::*};
use std::cell::RefCell;
use std::rc::Rc;

struct Particle {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    rot: f32,
    vrot: f32,
    w: f32,
    h: f32,
    color: gdk::RGBA,
    life: f32,
    ttl: f32,
    drag: f32,
    /// Tiras de papel balançam (flutuam) enquanto caem.
    flutter: f32,
}

pub struct FlightSpec {
    pub node: gsk::RenderNode,
    /// Tamanho do node (origem em 0,0).
    pub size: (f32, f32),
    pub from: graphene::Point,
    pub to: graphene::Point,
    pub arc: f32,
    pub scale_to: f32,
    pub spin: f32,
    pub ms: f32,
    pub opacity: (f32, f32),
}

struct Flight {
    spec: FlightSpec,
    t: f32,
    done: Option<Box<dyn FnOnce()>>,
}

struct Ghost {
    paintable: gdk::Paintable,
    rect: graphene::Rect,
    t: f32,
    ms: f32,
    /// Ponto para onde a imagem encolhe.
    focus: graphene::Point,
}

#[derive(Default)]
struct State {
    particles: Vec<Particle>,
    flights: Vec<Flight>,
    ghosts: Vec<Ghost>,
    last: i64,
    ticking: bool,
    seed: u32,
}

impl State {
    fn rand(&mut self) -> f32 {
        // xorshift — suficiente para confete.
        let mut x = self.seed.max(1);
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.seed = x;
        (x as f32) / (u32::MAX as f32)
    }
    fn alive(&self) -> bool {
        !(self.particles.is_empty() && self.flights.is_empty() && self.ghosts.is_empty())
    }
}

#[derive(Clone)]
pub struct FxLayer {
    canvas: Canvas,
    state: Rc<RefCell<State>>,
}

impl FxLayer {
    pub fn new() -> Self {
        let canvas = Canvas::new(0, 0);
        canvas.set_can_target(false);
        canvas.set_hexpand(true);
        canvas.set_vexpand(true);
        let state = Rc::new(RefCell::new(State {
            seed: glib::random_int(),
            ..Default::default()
        }));
        let st = state.clone();
        canvas.set_draw(move |_, s, _, _| draw(&st.borrow(), s));
        Self { canvas, state }
    }

    pub fn widget(&self) -> &Canvas {
        &self.canvas
    }

    fn ensure_tick(&self) {
        let mut st = self.state.borrow_mut();
        if st.ticking {
            return;
        }
        st.ticking = true;
        st.last = 0;
        drop(st);
        let state = self.state.clone();
        self.canvas.add_tick_callback(move |c, clock| {
            let now = clock.frame_time();
            let mut done_cbs: Vec<Box<dyn FnOnce()>> = Vec::new();
            let alive = {
                let mut st = state.borrow_mut();
                let dt = if st.last == 0 {
                    1.0 / 60.0
                } else {
                    ((now - st.last) as f32 / 1e6).min(0.05)
                };
                st.last = now;
                step(&mut st, dt, &mut done_cbs);
                let alive = st.alive();
                if !alive {
                    st.ticking = false;
                }
                alive
            };
            for cb in done_cbs {
                cb();
            }
            c.queue_draw();
            if alive {
                glib::ControlFlow::Continue
            } else {
                glib::ControlFlow::Break
            }
        });
    }

    /// Explosãozinha de confete saindo de (x, y).
    pub fn confetti(&self, x: f32, y: f32, color: gdk::RGBA, n: usize) {
        if !enabled() {
            return;
        }
        let mut st = self.state.borrow_mut();
        for i in 0..n {
            let a = st.rand() * std::f32::consts::TAU;
            let sp = 120.0 + st.rand() * 260.0;
            let mut c = color;
            // Alterna com tons mais claros/escuros da etiqueta.
            if i % 3 == 1 {
                c = gdk::RGBA::new(
                    lerp(c.red(), 1.0, 0.45),
                    lerp(c.green(), 1.0, 0.45),
                    lerp(c.blue(), 1.0, 0.45),
                    1.0,
                );
            } else if i % 3 == 2 {
                c = gdk::RGBA::new(c.red() * 0.75, c.green() * 0.75, c.blue() * 0.75, 1.0);
            }
            let (w, h) = (4.0 + st.rand() * 4.0, 3.0 + st.rand() * 3.0);
            let vrot = (st.rand() - 0.5) * 900.0;
            let ttl = 0.7 + st.rand() * 0.5;
            let rot = st.rand() * 360.0;
            st.particles.push(Particle {
                x,
                y,
                vx: a.cos() * sp,
                vy: a.sin() * sp - 160.0,
                rot,
                vrot,
                w,
                h,
                color: c,
                life: 0.0,
                ttl,
                drag: 2.2,
                flutter: 0.0,
            });
        }
        drop(st);
        self.ensure_tick();
    }

    /// Papel picado: o retângulo `r` vira tirinhas que caem com gravidade.
    pub fn shred(&self, r: graphene::Rect, color: gdk::RGBA) {
        if !enabled() {
            return;
        }
        let mut st = self.state.borrow_mut();
        let strips = 9;
        let sw = r.width() / strips as f32;
        for i in 0..strips {
            for j in 0..3 {
                let sh = r.height() / 3.0;
                let vx = (st.rand() - 0.5) * 90.0;
                let vy = -40.0 - st.rand() * 90.0;
                let vrot = (st.rand() - 0.5) * 240.0;
                let ttl = 1.1 + st.rand() * 0.5;
                let flutter = 2.0 + st.rand() * 3.0;
                let c = if (i + j) % 2 == 0 {
                    color
                } else {
                    gdk::RGBA::new(0.86, 0.87, 0.9, 1.0)
                };
                st.particles.push(Particle {
                    x: r.x() + sw * (i as f32 + 0.5),
                    y: r.y() + sh * (j as f32 + 0.5),
                    vx,
                    vy,
                    rot: 0.0,
                    vrot,
                    w: sw * 0.8,
                    h: sh * 0.95,
                    color: c,
                    life: 0.0,
                    ttl,
                    drag: 0.6,
                    flutter,
                });
            }
        }
        drop(st);
        self.ensure_tick();
    }

    /// Faz um node voar em arco (Bézier quadrática). `done` roda ao final
    /// (ou na hora, se as animações estiverem desligadas).
    pub fn fly(&self, spec: FlightSpec, done: impl FnOnce() + 'static) {
        if !enabled() {
            done();
            return;
        }
        self.state.borrow_mut().flights.push(Flight {
            spec,
            t: 0.0,
            done: Some(Box::new(done)),
        });
        self.ensure_tick();
    }

    /// Imagem congelada do conteúdo anterior encolhendo em direção a `focus`.
    pub fn ghost(&self, paintable: gdk::Paintable, rect: graphene::Rect, focus: graphene::Point) {
        if !enabled() {
            return;
        }
        self.state.borrow_mut().ghosts.push(Ghost {
            paintable,
            rect,
            t: 0.0,
            ms: 260.0,
            focus,
        });
        self.ensure_tick();
    }
}

fn step(st: &mut State, dt: f32, done: &mut Vec<Box<dyn FnOnce()>>) {
    const G: f32 = 900.0;
    for p in &mut st.particles {
        p.life += dt;
        p.vy += G * dt * if p.flutter > 0.0 { 0.35 } else { 1.0 };
        p.vx -= p.vx * p.drag * dt;
        if p.flutter > 0.0 {
            p.vx += (p.life * p.flutter * 3.0).sin() * 160.0 * dt;
        }
        p.x += p.vx * dt;
        p.y += p.vy * dt;
        p.rot += p.vrot * dt;
    }
    st.particles.retain(|p| p.life < p.ttl);
    for f in &mut st.flights {
        f.t += dt * 1000.0 / f.spec.ms;
        if f.t >= 1.0 {
            if let Some(cb) = f.done.take() {
                done.push(cb);
            }
        }
    }
    st.flights.retain(|f| f.t < 1.0);
    for g in &mut st.ghosts {
        g.t += dt * 1000.0 / g.ms;
    }
    st.ghosts.retain(|g| g.t < 1.0);
}

fn ease_in_out(t: f32) -> f32 {
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

fn draw(st: &State, s: &gtk::Snapshot) {
    for g in &st.ghosts {
        let t = 1.0 - (1.0 - g.t).powi(3);
        let k = lerp(1.0, 0.86, t);
        s.save();
        s.push_opacity((1.0 - t) as f64);
        s.translate(&graphene::Point::new(g.focus.x(), g.focus.y()));
        s.scale(k, k);
        s.translate(&graphene::Point::new(
            g.rect.x() - g.focus.x(),
            g.rect.y() - g.focus.y(),
        ));
        g.paintable
            .snapshot(s, g.rect.width() as f64, g.rect.height() as f64);
        s.pop();
        s.restore();
    }
    for f in &st.flights {
        let sp = &f.spec;
        let t = ease_in_out(f.t.clamp(0.0, 1.0));
        let (x0, y0, x2, y2) = (sp.from.x(), sp.from.y(), sp.to.x(), sp.to.y());
        let (x1, y1) = ((x0 + x2) / 2.0, y0.min(y2) - sp.arc);
        let u = 1.0 - t;
        let x = u * u * x0 + 2.0 * u * t * x1 + t * t * x2;
        let y = u * u * y0 + 2.0 * u * t * y1 + t * t * y2;
        let k = lerp(1.0, sp.scale_to, t);
        let (w, h) = sp.size;
        s.save();
        s.push_opacity(lerp(sp.opacity.0, sp.opacity.1, t) as f64);
        s.translate(&graphene::Point::new(x, y));
        s.rotate(sp.spin * t);
        s.scale(k, k);
        s.translate(&graphene::Point::new(-w / 2.0, -h / 2.0));
        s.append_node(&sp.node);
        s.pop();
        s.restore();
    }
    for p in &st.particles {
        let a = (1.0 - (p.life / p.ttl).powi(3)).clamp(0.0, 1.0);
        let mut c = p.color;
        c.set_alpha(c.alpha() * a);
        s.save();
        s.translate(&graphene::Point::new(p.x, p.y));
        s.rotate(p.rot);
        if p.flutter > 0.0 {
            // Tiras giram em 3D de forma barata: escala X oscilante.
            s.scale((p.life * p.flutter * 2.0).cos().abs().max(0.15), 1.0);
        }
        s.append_color(&c, &graphene::Rect::new(-p.w / 2.0, -p.h / 2.0, p.w, p.h));
        s.restore();
    }
}
