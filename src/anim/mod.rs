//! Helpers de animação. Cada valor animado é um [`Chan`]: guarda uma
//! `adw::Animation` reaproveitada e é sempre interrompível — um novo alvo parte
//! do valor e da velocidade atuais. O widget dono tem um único
//! `adw::CallbackAnimationTarget` que só chama `queue_draw()`; o `snapshot()`
//! lê `Chan::get()` e aplica transform/opacidade.

pub mod particles;

use adw::prelude::*;
use gtk::glib;
use std::cell::{Cell, RefCell};

/// Animações habilitadas nas configurações do sistema?
pub fn enabled() -> bool {
    gtk::Settings::default()
        .map(|s| s.is_gtk_enable_animations())
        .unwrap_or(true)
}

/// Alvo que apenas redesenha o widget.
pub fn redraw_target(widget: &impl IsA<gtk::Widget>) -> adw::AnimationTarget {
    let weak = widget.downgrade();
    adw::CallbackAnimationTarget::new(move |_| {
        if let Some(w) = weak.upgrade() {
            w.queue_draw();
        }
    })
    .upcast()
}

#[derive(Clone, Copy)]
pub struct Spring {
    pub damping: f64,
    pub stiffness: f64,
}

/// Mola com leve overshoot (padrão).
pub const BOUNCY: Spring = Spring {
    damping: 0.62,
    stiffness: 320.0,
};
/// Mola suave, sem quase nenhum overshoot.
pub const SMOOTH: Spring = Spring {
    damping: 0.9,
    stiffness: 380.0,
};
/// Mola elástica para efeitos de "brotar".
pub const JELLY: Spring = Spring {
    damping: 0.45,
    stiffness: 260.0,
};

pub struct Chan {
    anim: RefCell<Option<adw::Animation>>,
    rest: Cell<f64>,
}

impl Default for Chan {
    fn default() -> Self {
        Self::new(0.0)
    }
}

impl Chan {
    pub const fn new(v: f64) -> Self {
        Self {
            anim: RefCell::new(None),
            rest: Cell::new(v),
        }
    }

    pub fn get(&self) -> f64 {
        if let Some(a) = self.anim.borrow().as_ref() {
            if a.state() != adw::AnimationState::Idle {
                return a.value();
            }
        }
        self.rest.get()
    }

    /// Alvo final (para onde o canal vai ou onde já está).
    pub fn target(&self) -> f64 {
        self.rest.get()
    }

    pub fn busy(&self) -> bool {
        self.anim
            .borrow()
            .as_ref()
            .is_some_and(|a| a.state() == adw::AnimationState::Playing)
    }

    /// Salta direto para `v`, cancelando qualquer animação.
    pub fn set(&self, v: f64) {
        if let Some(a) = self.anim.take() {
            a.reset();
        }
        self.rest.set(v);
    }

    fn spring_impl(
        &self,
        w: &impl IsA<gtk::Widget>,
        t: &adw::AnimationTarget,
        to: f64,
        p: Spring,
        extra_velocity: f64,
    ) {
        let from = self.get();
        let existing = self
            .anim
            .borrow()
            .as_ref()
            .and_then(|a| a.clone().downcast::<adw::SpringAnimation>().ok());
        let params = adw::SpringParams::new(p.damping, 1.0, p.stiffness);
        let anim = match existing {
            Some(a) => {
                let v = if a.state() == adw::AnimationState::Playing {
                    a.velocity()
                } else {
                    0.0
                };
                a.set_value_from(from);
                a.set_value_to(to);
                a.set_spring_params(&params);
                a.set_initial_velocity(v + extra_velocity);
                a
            }
            None => {
                if let Some(old) = self.anim.take() {
                    old.reset();
                }
                let a = adw::SpringAnimation::new(w, from, to, params, t.clone());
                a.set_initial_velocity(extra_velocity);
                a.set_epsilon(0.002);
                self.anim.replace(Some(a.clone().upcast()));
                a
            }
        };
        self.rest.set(to);
        anim.play();
    }

    /// Vai até `to` com mola, partindo do estado atual.
    pub fn spring(&self, w: &impl IsA<gtk::Widget>, t: &adw::AnimationTarget, to: f64, p: Spring) {
        if (self.get() - to).abs() < 1e-4 && !self.busy() {
            self.set(to);
            return;
        }
        self.spring_impl(w, t, to, p, 0.0);
    }

    /// Dá um "empurrão" (velocidade) e volta ao repouso atual — pulinhos.
    pub fn kick(
        &self,
        w: &impl IsA<gtk::Widget>,
        t: &adw::AnimationTarget,
        velocity: f64,
        p: Spring,
    ) {
        let to = self.rest.get();
        self.spring_impl(w, t, to, p, velocity);
    }

    /// Interpolação com duração fixa (ms) de `from` até `to`.
    pub fn tween(
        &self,
        w: &impl IsA<gtk::Widget>,
        t: &adw::AnimationTarget,
        from: f64,
        to: f64,
        ms: u32,
        easing: adw::Easing,
    ) {
        if let Some(old) = self.anim.take() {
            old.reset();
        }
        let a = adw::TimedAnimation::new(w, from, to, ms, t.clone());
        a.set_easing(easing);
        self.anim.replace(Some(a.clone().upcast()));
        self.rest.set(to);
        a.play();
    }
}

/// Executa `f` depois de `ms` milissegundos (usado para cascatas).
pub fn after(ms: u32, f: impl FnOnce() + 'static) {
    if ms == 0 {
        f();
        return;
    }
    glib::timeout_add_local_once(std::time::Duration::from_millis(ms as u64), f);
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Tempo monotônico em ms.
pub fn now_ms() -> i64 {
    glib::monotonic_time() / 1000
}
