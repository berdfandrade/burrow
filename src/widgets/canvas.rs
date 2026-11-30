//! Widget genérico que desenha com um closure no `snapshot()`. Pode conter um
//! filho (ocupando toda a área) para aplicar transform/opacidade sobre ele.
//! Usado para ícones, estados vazios, barra de progresso, camada de partículas
//! e o painel de prévia.

use gtk::{glib, prelude::*, subclass::prelude::*};
use std::cell::{Cell, OnceCell, RefCell};

type DrawFn = Box<dyn Fn(&Canvas, &gtk::Snapshot, f32, f32)>;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Canvas {
        pub draw: RefCell<Option<DrawFn>>,
        pub size: Cell<(i32, i32)>,
        pub child: RefCell<Option<gtk::Widget>>,
        pub target: OnceCell<adw::AnimationTarget>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Canvas {
        const NAME: &'static str = "BurrowCanvas";
        type Type = super::Canvas;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Canvas {
        fn dispose(&self) {
            if let Some(c) = self.child.take() {
                c.unparent();
            }
        }
    }

    impl WidgetImpl for Canvas {
        fn measure(&self, o: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            let (w, h) = self.size.get();
            let fixed = if o == gtk::Orientation::Horizontal {
                w
            } else {
                h
            };
            match self.child.borrow().as_ref() {
                Some(c) => {
                    let (min, nat, _, _) = c.measure(o, for_size);
                    (min.max(fixed), nat.max(fixed), -1, -1)
                }
                None => (fixed, fixed, -1, -1),
            }
        }

        fn size_allocate(&self, w: i32, h: i32, baseline: i32) {
            if let Some(c) = self.child.borrow().as_ref() {
                c.allocate(w, h, baseline, None);
            }
        }

        fn snapshot(&self, s: &gtk::Snapshot) {
            let obj = self.obj();
            let (w, h) = (obj.width() as f32, obj.height() as f32);
            if let Some(d) = self.draw.borrow().as_ref() {
                d(&obj, s, w, h);
            } else if let Some(c) = self.child.borrow().as_ref() {
                obj.snapshot_child(c, s);
            }
        }
    }
}

glib::wrapper! {
    pub struct Canvas(ObjectSubclass<imp::Canvas>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Canvas {
    pub fn new(w: i32, h: i32) -> Self {
        let c: Self = glib::Object::new();
        c.imp().size.set((w, h));
        c
    }

    pub fn with_child(child: &impl IsA<gtk::Widget>) -> Self {
        let c = Self::new(0, 0);
        child.set_parent(&c);
        c.imp().child.replace(Some(child.clone().upcast()));
        c
    }

    pub fn set_draw(&self, f: impl Fn(&Canvas, &gtk::Snapshot, f32, f32) + 'static) {
        self.imp().draw.replace(Some(Box::new(f)));
        self.queue_draw();
    }

    pub fn child(&self) -> Option<gtk::Widget> {
        self.imp().child.borrow().clone()
    }

    /// Alvo de animação compartilhado do widget (só chama `queue_draw`).
    pub fn target(&self) -> adw::AnimationTarget {
        self.imp()
            .target
            .get_or_init(|| crate::anim::redraw_target(self))
            .clone()
    }

    /// Canvas que desenha um ícone de traço com a cor CSS do widget.
    pub fn icon(d: &'static str, size: i32, width: f32) -> Self {
        let c = Self::new(size, size);
        c.add_css_class("icon");
        c.set_valign(gtk::Align::Center);
        c.set_halign(gtk::Align::Center);
        c.set_can_target(false);
        c.set_draw(move |c, s, w, h| {
            let sz = size as f32;
            s.save();
            s.translate(&gtk::graphene::Point::new(
                ((w - sz) / 2.0).round(),
                ((h - sz) / 2.0).round(),
            ));
            crate::icons::stroke(s, d, sz, &c.color(), width);
            s.restore();
        });
        c
    }
}
