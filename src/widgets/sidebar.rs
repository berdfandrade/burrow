//! Barra lateral: Favoritos, Locais (com volumes do `gio::VolumeMonitor`) e
//! Etiquetas. Itens aceitam arquivos soltos; a Lixeira "mastiga".

use super::Canvas;
use crate::anim::{self, Chan};
use crate::i18n::{tr, volume_name};
use crate::icons;
use crate::theme;
use gtk::{gdk, gio, glib, graphene, gsk, prelude::*};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[derive(Clone)]
pub enum Place {
    Location(gio::File),
    Volume(gio::Volume),
    Tag(u8),
}

struct Entry {
    row: gtk::ListBoxRow,
    place: Place,
    fx: Canvas,
    bounce: Chan,
    badge: RefCell<Option<(String, i64)>>,
    is_trash: bool,
}

type PickFn = Box<dyn Fn(&Place)>;
type DropFn = Box<dyn Fn(Vec<gio::File>, &Place, gdk::ModifierType)>;

#[derive(Default)]
struct Inner {
    list: gtk::ListBox,
    entries: RefCell<Vec<Rc<Entry>>>,
    monitor: RefCell<Option<gio::VolumeMonitor>>,
    projects: RefCell<Option<gio::File>>,
    on_pick: RefCell<Option<PickFn>>,
    on_drop: RefCell<Option<DropFn>>,
    current: RefCell<Option<gio::File>>,
    tag_filter: Cell<u8>,
}

#[derive(Clone)]
pub struct Sidebar {
    pub root: gtk::ScrolledWindow,
    inner: Rc<Inner>,
}

fn user_dir(d: glib::UserDirectory) -> Option<gio::File> {
    let p = glib::user_special_dir(d)?;
    (p != glib::home_dir()).then(|| gio::File::for_path(p))
}

impl Sidebar {
    pub fn new() -> Self {
        let inner = Rc::new(Inner::default());
        inner.list.add_css_class("sidebar-list");
        inner.list.set_selection_mode(gtk::SelectionMode::Single);
        let root = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&inner.list)
            .width_request(212)
            .build();
        root.add_css_class("sidebar");

        let weak = Rc::downgrade(&inner);
        inner.list.connect_row_activated(move |_, row| {
            let Some(inner) = weak.upgrade() else { return };
            let place = inner
                .entries
                .borrow()
                .iter()
                .find(|e| &e.row == row)
                .map(|e| e.place.clone());
            if let (Some(p), Some(cb)) = (place, inner.on_pick.borrow().as_ref()) {
                cb(&p);
            };
        });

        let monitor = gio::VolumeMonitor::get();
        let w = Rc::downgrade(&inner);
        let rebuild = move || {
            if let Some(i) = w.upgrade() {
                Self::rebuild(&i);
            }
        };
        let r = rebuild.clone();
        monitor.connect_mount_added(move |_, _| r());
        let r = rebuild.clone();
        monitor.connect_mount_removed(move |_, _| r());
        let r = rebuild.clone();
        monitor.connect_volume_added(move |_, _| r());
        monitor.connect_volume_removed(move |_, _| rebuild());
        inner.monitor.replace(Some(monitor));

        Self::rebuild(&inner);

        // "Projetos" só aparece se existir (verificado em background).
        let w = Rc::downgrade(&inner);
        glib::spawn_future_local(async move {
            for name in ["Projetos", "Projects", "projetos", "projects"] {
                let f = gio::File::for_path(glib::home_dir().join(name));
                if f.query_info_future(
                    "standard::type",
                    gio::FileQueryInfoFlags::NONE,
                    glib::Priority::LOW,
                )
                .await
                .is_ok_and(|i| i.file_type() == gio::FileType::Directory)
                {
                    if let Some(i) = w.upgrade() {
                        i.projects.replace(Some(f));
                        Self::rebuild(&i);
                    }
                    return;
                }
            }
        });

        Self { root, inner }
    }

    pub fn connect_pick(&self, f: impl Fn(&Place) + 'static) {
        self.inner.on_pick.replace(Some(Box::new(f)));
    }

    pub fn connect_drop(&self, f: impl Fn(Vec<gio::File>, &Place, gdk::ModifierType) + 'static) {
        self.inner.on_drop.replace(Some(Box::new(f)));
    }

    fn rebuild(inner: &Rc<Inner>) {
        while let Some(child) = inner.list.first_child() {
            inner.list.remove(&child);
        }
        inner.entries.borrow_mut().clear();

        let spacer = gtk::ListBoxRow::builder()
            .selectable(false)
            .activatable(false)
            .build();
        spacer.set_size_request(-1, 18);
        spacer.add_css_class("spacer");
        inner.list.append(&spacer);

        let home = gio::File::for_path(glib::home_dir());
        let user = glib::user_name().to_string_lossy().to_string();
        Self::title(inner, tr("Favoritos"));
        Self::add(
            inner,
            tr("Recentes"),
            icons::RECENT,
            Place::Location(gio::File::for_uri("recent:///")),
        );
        Self::add(inner, &user, icons::HOME, Place::Location(home));
        use glib::UserDirectory as D;
        for (label, icon, dir) in [
            ("Área de trabalho", icons::DESKTOP, D::Desktop),
            ("Documentos", icons::DOCS, D::Documents),
            ("Downloads", icons::DOWNLOAD, D::Downloads),
            ("Imagens", icons::IMAGES, D::Pictures),
        ] {
            if let Some(f) = user_dir(dir) {
                Self::add(inner, tr(label), icon, Place::Location(f));
            }
        }
        if let Some(p) = inner.projects.borrow().clone() {
            Self::add(inner, tr("Projetos"), icons::CODE, Place::Location(p));
        }

        Self::title(inner, tr("Locais"));
        Self::add(
            inner,
            tr("Sistema de arquivos"),
            icons::FS,
            Place::Location(gio::File::for_path("/")),
        );
        if let Some(mon) = inner.monitor.borrow().as_ref() {
            for m in mon.mounts() {
                if m.is_shadowed()
                    || m.root()
                        .path()
                        .is_some_and(|p| p == std::path::Path::new("/"))
                {
                    continue;
                }
                Self::add(
                    inner,
                    &volume_name(&m.name()),
                    icons::DISK,
                    Place::Location(m.root()),
                );
            }
            for v in mon.volumes() {
                if v.get_mount().is_none() && v.can_mount() {
                    Self::add(
                        inner,
                        &volume_name(&v.name()),
                        icons::DISK,
                        Place::Volume(v),
                    );
                }
            }
        }
        Self::add(
            inner,
            tr("Rede"),
            icons::NET,
            Place::Location(gio::File::for_uri("network:///")),
        );
        Self::add(
            inner,
            tr("Lixeira"),
            icons::TRASH,
            Place::Location(gio::File::for_uri("trash:///")),
        );

        Self::title(inner, tr("Etiquetas"));
        for (i, _) in theme::TAGS.iter().enumerate() {
            Self::add_tag(inner, i as u8 + 1);
        }
        let cur = inner.current.borrow().clone();
        if let Some(c) = cur {
            Self::highlight_inner(inner, &c);
        }
        let tf = inner.tag_filter.get();
        Self::mark_tag(inner, tf);
    }

    fn title(inner: &Inner, text: &str) {
        let label = gtk::Label::builder().label(text).xalign(0.0).build();
        label.add_css_class("side-title");
        let row = gtk::ListBoxRow::builder()
            .child(&label)
            .selectable(false)
            .activatable(false)
            .build();
        row.add_css_class("title-row");
        inner.list.append(&row);
    }

    fn add(inner: &Rc<Inner>, label: &str, icon: &'static str, place: Place) {
        let b = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        b.append(&Canvas::icon(icon, 17, 1.8));
        let l = gtk::Label::builder()
            .label(label)
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        b.append(&l);
        let is_trash =
            matches!(&place, Place::Location(f) if f.uri_scheme().as_deref() == Some("trash"));
        Self::push(inner, b, place, is_trash);
    }

    fn add_tag(inner: &Rc<Inner>, tag: u8) {
        let b = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let dot = Canvas::new(17, 17);
        let color = theme::tag_color(tag).unwrap_or(gdk::RGBA::BLACK);
        dot.set_draw(move |_, s, w, h| super::file_tile::dot(s, w / 2.0, h / 2.0, 5.0, &color));
        b.append(&dot);
        let name = tr(theme::TAGS[(tag - 1) as usize].0);
        b.append(
            &gtk::Label::builder()
                .label(name)
                .xalign(0.0)
                .hexpand(true)
                .build(),
        );
        Self::push(inner, b, Place::Tag(tag), false);
    }

    fn push(inner: &Rc<Inner>, content: gtk::Box, place: Place, is_trash: bool) {
        let fx = Canvas::with_child(&content);
        let row = gtk::ListBoxRow::builder().child(&fx).build();
        row.add_css_class("side-row");
        let entry = Rc::new(Entry {
            row: row.clone(),
            place,
            fx: fx.clone(),
            bounce: Chan::new(0.0),
            badge: RefCell::new(None),
            is_trash,
        });

        let e = Rc::downgrade(&entry);
        fx.set_draw(move |c, s, w, h| {
            let Some(e) = e.upgrade() else { return };
            let v = e.bounce.get() as f32;
            s.save();
            if v.abs() > 1e-3 {
                // Squash & stretch ancorado no ícone (lado esquerdo).
                let (px, py) = (18.0, h / 2.0);
                s.translate(&graphene::Point::new(px, py));
                if e.is_trash {
                    s.scale(1.0 + 0.22 * v, 1.0 - 0.22 * v);
                } else {
                    s.scale(1.0 + 0.08 * v, 1.0 + 0.08 * v);
                }
                s.translate(&graphene::Point::new(-px, -py));
            }
            if let Some(child) = c.child() {
                c.snapshot_child(&child, s);
            }
            s.restore();
            let badge = e.badge.borrow().clone();
            if let Some((text, until)) = badge.as_ref() {
                if anim::now_ms() < *until {
                    let layout = c.create_pango_layout(Some(text));
                    let (_, lr) = layout.pixel_extents();
                    let bw = lr.width() as f32 + 12.0;
                    let bh = lr.height() as f32 + 2.0;
                    let r = graphene::Rect::new(w - bw - 4.0, (h - bh) / 2.0, bw, bh);
                    s.push_rounded_clip(&gsk::RoundedRect::from_rect(r, bh / 2.0));
                    s.append_color(&theme::palette().accent, &r);
                    s.pop();
                    s.save();
                    s.translate(&graphene::Point::new(r.x() + 6.0, r.y() + 1.0));
                    s.append_layout(&layout, &gdk::RGBA::WHITE);
                    s.restore();
                }
            }
        });

        // Soltar arquivos aqui: pastas recebem, Lixeira joga fora.
        // Recentes e Rede não são pastas de verdade: não aceitam arquivos.
        let droppable = matches!(&entry.place, Place::Location(f)
            if !matches!(f.uri_scheme().as_deref(), Some("recent" | "network")));
        if droppable {
            let target = crate::views::file_drop_target();
            let w = Rc::downgrade(inner);
            let e = Rc::downgrade(&entry);
            target.connect_drop(move |t, value, _, _| {
                let (Some(inner), Some(e)) = (w.upgrade(), e.upgrade()) else {
                    return false;
                };
                let Ok(list) = value.get::<gdk::FileList>() else {
                    return false;
                };
                if let Some(cb) = inner.on_drop.borrow().as_ref() {
                    cb(list.files(), &e.place, t.current_event_state());
                }
                true
            });
            let r = row.clone();
            target.connect_enter(move |t, _, _| {
                r.add_css_class("drop-hover");
                crate::views::drop_action(t)
            });
            let r = row.clone();
            target.connect_leave(move |_| r.remove_css_class("drop-hover"));
            row.add_controller(target);
        }

        inner.list.append(&row);
        inner.entries.borrow_mut().push(entry);
    }

    fn highlight_inner(inner: &Inner, location: &gio::File) {
        let row = inner.entries.borrow().iter().find_map(|e| match &e.place {
            Place::Location(f) if f.equal(location) => Some(e.row.clone()),
            _ => None,
        });
        match row {
            Some(r) => inner.list.select_row(Some(&r)),
            None => inner.list.unselect_all(),
        }
    }

    /// Marca o item da barra lateral correspondente à pasta atual.
    pub fn highlight(&self, location: &gio::File) {
        self.inner.current.replace(Some(location.clone()));
        Self::highlight_inner(&self.inner, location);
    }

    fn mark_tag(inner: &Inner, tag: u8) {
        for e in inner.entries.borrow().iter() {
            if let Place::Tag(t) = e.place {
                if t == tag && tag != 0 {
                    e.row.add_css_class("active");
                } else {
                    e.row.remove_css_class("active");
                }
            }
        }
    }

    pub fn set_tag_filter(&self, tag: u8) {
        self.inner.tag_filter.set(tag);
        Self::mark_tag(&self.inner, tag);
    }

    fn find(&self, pred: impl Fn(&Entry) -> bool) -> Option<Rc<Entry>> {
        self.inner
            .entries
            .borrow()
            .iter()
            .find(|e| pred(e))
            .cloned()
    }

    fn icon_point(e: &Entry, rel: &impl IsA<gtk::Widget>) -> Option<graphene::Point> {
        e.fx.compute_point(rel, &graphene::Point::new(18.0, e.fx.height() as f32 / 2.0))
    }

    /// Centro do ícone da Lixeira em coordenadas de `rel`.
    pub fn trash_point(&self, rel: &impl IsA<gtk::Widget>) -> Option<graphene::Point> {
        self.find(|e| e.is_trash)
            .and_then(|e| Self::icon_point(&e, rel))
    }

    pub fn point_for(
        &self,
        file: &gio::File,
        rel: &impl IsA<gtk::Widget>,
    ) -> Option<graphene::Point> {
        self.find(|e| matches!(&e.place, Place::Location(f) if f.equal(file)))
            .and_then(|e| Self::icon_point(&e, rel))
    }

    fn bump(e: &Entry, text: String, velocity: f64) {
        e.bounce.kick(&e.fx, &e.fx.target(), velocity, anim::BOUNCY);
        e.badge.replace(Some((text, anim::now_ms() + 1000)));
        let w = e.fx.downgrade();
        anim::after(1010, move || {
            if let Some(c) = w.upgrade() {
                c.queue_draw();
            }
        });
    }

    /// A lixeira "mastiga" e mostra o contador por 1 s.
    pub fn chomp(&self, count: usize) {
        if let Some(e) = self.find(|e| e.is_trash) {
            Self::bump(&e, count.to_string(), 14.0);
        }
    }

    /// Pasta da barra lateral pula com um selo "+N".
    pub fn bounce(&self, file: &gio::File, n: usize) -> bool {
        match self.find(|e| matches!(&e.place, Place::Location(f) if f.equal(file))) {
            Some(e) => {
                Self::bump(&e, format!("+{n}"), 6.0);
                true
            }
            None => false,
        }
    }
}

/// Usado pela janela para montar um volume ao clicar.
pub async fn mount_volume(v: &gio::Volume, parent: &gtk::Window) -> Option<gio::File> {
    let op = gtk::MountOperation::new(Some(parent));
    v.mount_future(gio::MountMountFlags::NONE, Some(&op))
        .await
        .ok()?;
    v.get_mount().map(|m| m.root())
}
