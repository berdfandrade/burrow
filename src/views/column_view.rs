//! Colunas encadeadas (estilo Finder) + painel de informações.
//! As colunas mostram a cadeia de pastas da raiz da navegação até a pasta
//! atual; colunas que já batem com a cadeia são reaproveitadas.

use super::{fmt_date_time, fmt_size, quick_look, tile_factory};
use crate::i18n::tr;
use crate::icons;
use crate::model::{Directory, FileItem};
use crate::theme;
use crate::widgets::{Canvas, Mode};
use crate::window::WeakWin;
use gtk::{gdk, gio, glib, graphene, gsk, prelude::*};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

struct Col {
    location: gio::File,
    /// Mantém a listagem e o monitor da coluna vivos.
    _dir: Directory,
    filter: gtk::CustomFilter,
    sel: gtk::SingleSelection,
    list: gtk::ListView,
    frame: gtk::ScrolledWindow,
    pending: RefCell<Option<gio::File>>,
}

struct Inner {
    win: WeakWin,
    strip: gtk::Box,
    scroller: gtk::ScrolledWindow,
    info: InfoPanel,
    cols: RefCell<Vec<Rc<Col>>>,
    root_loc: RefCell<Option<gio::File>>,
    guard: Cell<bool>,
    show_hidden: Cell<bool>,
}

#[derive(Clone)]
pub struct ColumnBrowser {
    pub root: gtk::ScrolledWindow,
    inner: Rc<Inner>,
}

impl ColumnBrowser {
    pub fn new(win: &WeakWin) -> Self {
        let strip = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        strip.add_css_class("column-strip");
        let scroller = gtk::ScrolledWindow::builder()
            .vscrollbar_policy(gtk::PolicyType::Never)
            .child(&strip)
            .vexpand(true)
            .hexpand(true)
            .build();
        let info = InfoPanel::new(win);
        strip.append(&info.root);
        let inner = Rc::new(Inner {
            win: win.clone(),
            strip,
            scroller: scroller.clone(),
            info,
            cols: RefCell::default(),
            root_loc: RefCell::default(),
            guard: Cell::new(false),
            show_hidden: Cell::new(false),
        });
        Self {
            root: scroller,
            inner,
        }
    }

    pub fn set_show_hidden(&self, on: bool) {
        self.inner.show_hidden.set(on);
        for c in self.inner.cols.borrow().iter() {
            c.filter.changed(gtk::FilterChange::Different);
        }
    }

    /// Mostra a cadeia de colunas até `location`.
    pub fn show(&self, location: &gio::File) {
        let inner = &self.inner;
        let root = inner.root_loc.borrow().clone();
        let root = match root {
            Some(r) if r.equal(location) || location.has_prefix(&r) => r,
            _ => location.clone(),
        };
        inner.root_loc.replace(Some(root.clone()));
        let mut chain = vec![location.clone()];
        let mut cur = location.clone();
        while !cur.equal(&root) {
            match cur.parent() {
                Some(p) => {
                    chain.push(p.clone());
                    cur = p;
                }
                None => break,
            }
            if chain.len() > 64 {
                break;
            }
        }
        chain.reverse();

        let keep = {
            let cols = inner.cols.borrow();
            cols.iter()
                .zip(&chain)
                .take_while(|(c, f)| c.location.equal(*f))
                .count()
        };
        let removed: Vec<Rc<Col>> = inner.cols.borrow_mut().drain(keep..).collect();
        for c in removed {
            inner.strip.remove(&c.frame);
        }
        for f in chain.iter().skip(keep) {
            let col = Self::make_col(inner, f);
            inner.strip.insert_child_after(
                &col.frame,
                inner
                    .cols
                    .borrow()
                    .last()
                    .map(|c| c.frame.upcast_ref::<gtk::Widget>()),
            );
            inner.cols.borrow_mut().push(col);
        }
        let cols = inner.cols.borrow().clone();
        let n = cols.len();
        for (i, c) in cols.iter().enumerate() {
            if i + 1 < n {
                c.list.add_css_class("inactive");
                Self::select_child(inner, c, &chain[i + 1]);
            } else {
                c.list.remove_css_class("inactive");
                inner.guard.set(true);
                c.sel.unselect_all();
                inner.guard.set(false);
            }
        }
        inner.info.clear();
        // Rola até a última coluna depois do layout.
        let sc = inner.scroller.clone();
        glib::idle_add_local_once(move || {
            let adj = sc.hadjustment();
            adj.set_value(adj.upper() - adj.page_size());
        });
    }

    fn make_col(inner: &Rc<Inner>, location: &gio::File) -> Rc<Col> {
        let dir = Directory::new();
        let w = Rc::downgrade(inner);
        let filter = gtk::CustomFilter::new(move |o| {
            let show = w.upgrade().is_some_and(|i| i.show_hidden.get());
            show || !o.downcast_ref::<FileItem>().is_some_and(|i| i.is_hidden())
        });
        let filtered = gtk::FilterListModel::new(Some(dir.store().clone()), Some(filter.clone()));
        let sorted =
            gtk::SortListModel::new(Some(filtered), Some(crate::model::sort::default_sorter()));
        let sel = gtk::SingleSelection::new(Some(sorted));
        sel.set_autoselect(false);
        sel.set_can_unselect(true);
        let list = gtk::ListView::new(
            Some(sel.clone()),
            Some(tile_factory(Mode::Column, inner.win.clone())),
        );
        list.add_css_class("column-list");
        let frame = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&list)
            .width_request(210)
            .build();
        frame.add_css_class("column");
        let col = Rc::new(Col {
            location: location.clone(),
            _dir: dir.clone(),
            filter,
            sel: sel.clone(),
            list: list.clone(),
            frame,
            pending: RefCell::new(None),
        });
        let (wi, wc) = (Rc::downgrade(inner), Rc::downgrade(&col));
        sel.connect_selected_item_notify(move |_| {
            if let (Some(i), Some(c)) = (wi.upgrade(), wc.upgrade()) {
                Self::on_select(&i, &c);
            }
        });
        let (wi, wc) = (Rc::downgrade(inner), Rc::downgrade(&col));
        sel.connect_items_changed(move |_, _, _, _| {
            if let (Some(i), Some(c)) = (wi.upgrade(), wc.upgrade()) {
                if let Some(win) = i.win.upgrade() {
                    win.refresh_status();
                }
                let p = c.pending.borrow().clone();
                if let Some(p) = p {
                    Self::select_child(&i, &c, &p);
                }
            }
        });
        let w = inner.win.clone();
        list.connect_activate(move |lv, pos| {
            let item = lv
                .model()
                .and_then(|m| m.item(pos))
                .and_downcast::<FileItem>();
            if let (Some(win), Some(item)) = (w.upgrade(), item) {
                if !item.is_dir() {
                    win.open_item(&item);
                }
            }
        });
        // Soltar no vazio de uma coluna = a pasta daquela coluna.
        let target = super::file_drop_target();
        let (w, dest) = (inner.win.clone(), location.clone());
        target.connect_drop(move |t, value, _, _| {
            let (Some(win), Ok(list)) = (w.upgrade(), value.get::<gdk::FileList>()) else {
                return false;
            };
            win.drop_files(list.files(), &dest, t.current_event_state());
            true
        });
        list.add_controller(target);
        Self::attach_keys(inner, &col);
        dir.load(location);
        col
    }

    fn attach_keys(inner: &Rc<Inner>, col: &Rc<Col>) {
        let keys = gtk::EventControllerKey::new();
        let (wi, wc) = (Rc::downgrade(inner), Rc::downgrade(col));
        keys.connect_key_pressed(move |_, key, _, mods| {
            let (Some(i), Some(c)) = (wi.upgrade(), wc.upgrade()) else {
                return glib::Propagation::Proceed;
            };
            if mods.intersects(gdk::ModifierType::ALT_MASK | gdk::ModifierType::CONTROL_MASK) {
                return glib::Propagation::Proceed;
            }
            let cols = i.cols.borrow().clone();
            let idx = cols.iter().position(|x| Rc::ptr_eq(x, &c)).unwrap_or(0);
            match key {
                gdk::Key::Left if idx > 0 => {
                    let prev = cols[idx - 1].clone();
                    if let Some(win) = i.win.upgrade() {
                        win.navigate(&prev.location, true);
                    }
                    prev.list.grab_focus();
                    glib::Propagation::Stop
                }
                gdk::Key::Right => {
                    if let Some(next) = cols.get(idx + 1) {
                        if next.sel.n_items() > 0 {
                            next.sel.set_selected(0);
                            next.list.grab_focus();
                        }
                    }
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
        col.list.add_controller(keys);
    }

    fn select_child(inner: &Inner, col: &Col, child: &gio::File) {
        let n = col.sel.n_items();
        let found = (0..n).find(|&i| {
            col.sel
                .item(i)
                .and_downcast_ref::<FileItem>()
                .is_some_and(|it| it.real_file().equal(child) || it.file().equal(child))
        });
        match found {
            Some(i) => {
                col.pending.replace(None);
                inner.guard.set(true);
                col.sel.set_selected(i);
                inner.guard.set(false);
                col.list.scroll_to(i, gtk::ListScrollFlags::NONE, None);
            }
            None => {
                col.pending.replace(Some(child.clone()));
            }
        }
    }

    fn on_select(inner: &Rc<Inner>, col: &Rc<Col>) {
        if inner.guard.get() {
            return;
        }
        col.pending.replace(None);
        let Some(item) = col.sel.selected_item().and_downcast::<FileItem>() else {
            return;
        };
        let Some(win) = inner.win.upgrade() else {
            return;
        };
        if item.is_dir() {
            win.navigate(&item.real_file(), true);
            return;
        }
        let is_last = inner
            .cols
            .borrow()
            .last()
            .is_some_and(|c| Rc::ptr_eq(c, col));
        if !is_last {
            win.navigate(&col.location, true);
            // `navigate` limpou a seleção da (agora última) coluna: refaz.
            if let Some(pos) = (0..col.sel.n_items())
                .find(|&i| col.sel.item(i).as_ref() == Some(item.upcast_ref()))
            {
                inner.guard.set(true);
                col.sel.set_selected(pos);
                inner.guard.set(false);
            }
        }
        inner.info.show(&item);
        win.column_file_selected(Some(&item));
    }

    /// Itens selecionados na coluna mais funda.
    pub fn selection(&self) -> Vec<FileItem> {
        let cols = self.inner.cols.borrow();
        cols.last()
            .and_then(|c| c.sel.selected_item().and_downcast::<FileItem>())
            .into_iter()
            .collect()
    }

    /// Seleciona o item `n` da última coluna (como um clique).
    pub fn select_in_last(&self, n: u32) {
        let col = self.inner.cols.borrow().last().cloned();
        if let Some(c) = col {
            c.sel.set_selected(n);
        }
    }

    /// Seleciona `file` na última coluna (mostrando suas informações).
    /// Devolve `false` se a coluna ainda não o listou.
    pub fn select_file(&self, file: &gio::File) -> bool {
        let Some(col) = self.inner.cols.borrow().last().cloned() else {
            return false;
        };
        let found = (0..col.sel.n_items()).find(|&i| {
            col.sel
                .item(i)
                .and_downcast_ref::<FileItem>()
                .is_some_and(|it| it.real_file().equal(file) || it.file().equal(file))
        });
        let Some(i) = found else { return false };
        col.sel.set_selected(i);
        col.list.scroll_to(i, gtk::ListScrollFlags::FOCUS, None);
        true
    }

    pub fn focus_last(&self) {
        if let Some(c) = self.inner.cols.borrow().last() {
            c.list.grab_focus();
        }
    }

    pub fn reset_root(&self) {
        self.inner.root_loc.replace(None);
    }

    pub fn last_count(&self) -> u32 {
        self.inner
            .cols
            .borrow()
            .last()
            .map(|c| c.sel.n_items())
            .unwrap_or(0)
    }
}

// ------------------------------------------------------------ painel de info

#[derive(Clone)]
struct InfoPanel {
    root: gtk::Box,
    icon: Canvas,
    name: gtk::Label,
    sub: gtk::Label,
    created: gtk::Label,
    modified: gtk::Label,
    perms: gtk::Label,
    owner: gtk::Label,
    tag: gtk::Label,
    tag_dot: Canvas,
    open_with: gtk::MenuButton,
    item: Rc<RefCell<Option<FileItem>>>,
    big: Rc<RefCell<Option<gdk::Texture>>>,
    win: WeakWin,
}

impl InfoPanel {
    fn new(win: &WeakWin) -> Self {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 14);
        root.add_css_class("info-panel");
        root.set_hexpand(true);
        root.set_width_request(260);

        let item: Rc<RefCell<Option<FileItem>>> = Rc::default();
        let big: Rc<RefCell<Option<gdk::Texture>>> = Rc::default();
        let icon = Canvas::new(120, 120);
        icon.set_halign(gtk::Align::Center);
        let (it, bg) = (Rc::downgrade(&item), Rc::downgrade(&big));
        icon.set_draw(move |c, s, w, h| draw_big_icon(c, s, w, h, &it, &bg));
        root.append(&icon);

        let name = gtk::Label::builder()
            .wrap(true)
            .justify(gtk::Justification::Center)
            .build();
        name.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        name.add_css_class("info-name");
        let sub = gtk::Label::new(None);
        sub.add_css_class("info-sub");
        let head = gtk::Box::new(gtk::Orientation::Vertical, 2);
        head.append(&name);
        head.append(&sub);
        root.append(&head);

        let grid = gtk::Grid::builder()
            .row_spacing(8)
            .column_spacing(10)
            .build();
        grid.add_css_class("info-grid");
        let mk = |row: i32, label: &str| -> gtk::Label {
            let k = gtk::Label::builder()
                .label(label)
                .xalign(0.0)
                .width_request(80)
                .build();
            k.add_css_class("sub");
            let v = gtk::Label::builder()
                .xalign(0.0)
                .hexpand(true)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .build();
            grid.attach(&k, 0, row, 1, 1);
            grid.attach(&v, 1, row, 1, 1);
            v
        };
        let created = mk(0, tr("Criado"));
        let modified = mk(1, tr("Modificado"));
        let perms = mk(2, tr("Permissões"));
        perms.add_css_class("mono");
        let owner = mk(3, tr("Dono"));
        let k = gtk::Label::builder()
            .label(tr("Etiquetas"))
            .xalign(0.0)
            .build();
        k.add_css_class("sub");
        let tag_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let tag_dot = Canvas::new(9, 9);
        let tag = gtk::Label::new(None);
        tag_box.append(&tag_dot);
        tag_box.append(&tag);
        grid.attach(&k, 0, 4, 1, 1);
        grid.attach(&tag_box, 1, 4, 1, 1);
        root.append(&grid);

        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        buttons.set_halign(gtk::Align::Center);
        let open_with = gtk::MenuButton::builder()
            .child(&gtk::Label::new(Some(tr("Abrir com…"))))
            .build();
        open_with.add_css_class("pill-button");
        let term = gtk::Button::with_label(tr("Abrir terminal aqui"));
        term.add_css_class("pill-button");
        buttons.append(&open_with);
        buttons.append(&term);
        root.append(&buttons);

        let this = Self {
            root,
            icon,
            name,
            sub,
            created,
            modified,
            perms,
            owner,
            tag,
            tag_dot,
            open_with,
            item,
            big,
            win: win.clone(),
        };
        let t = this.clone();
        this.open_with.set_create_popup_func(move |mb| {
            if let (Some(item), Some(win)) = (t.item.borrow().clone(), t.win.upgrade()) {
                mb.set_popover(Some(&win.open_with_popover(&item)));
            }
        });
        let t = this.clone();
        term.connect_clicked(move |_| {
            if let (Some(win), Some(item)) = (t.win.upgrade(), t.item.borrow().as_ref()) {
                if let Some(p) = item.real_file().parent() {
                    win.open_terminal(&p);
                }
            }
        });
        this.root.set_visible(false);
        this
    }

    fn clear(&self) {
        self.item.replace(None);
        self.root.set_visible(false);
    }

    fn show(&self, item: &FileItem) {
        self.item.replace(Some(item.clone()));
        self.big.replace(None);
        self.root.set_visible(true);
        self.name.set_text(&item.name());
        self.sub
            .set_text(&format!("{} · {}", item.kind(), fmt_size(item.size())));
        match theme::tag_color(item.tag()) {
            Some(c) => {
                self.tag
                    .set_text(tr(theme::TAGS[(item.tag() - 1) as usize].0));
                self.tag_dot.set_draw(move |_, s, w, h| {
                    crate::widgets::file_tile::dot(s, w / 2.0, h / 2.0, 4.5, &c)
                });
                self.tag_dot.set_visible(true);
            }
            None => {
                self.tag.set_text("—");
                self.tag_dot.set_visible(false);
            }
        }
        for l in [&self.created, &self.modified, &self.perms, &self.owner] {
            l.set_text("…");
        }
        self.icon.queue_draw();
        let this = self.clone();
        let file = item.real_file();
        let weak_item = item.downgrade();
        glib::spawn_future_local(async move {
            let info = file
                .query_info_future(
                    "time::created,time::modified,unix::mode,owner::user,standard::type",
                    gio::FileQueryInfoFlags::NONE,
                    glib::Priority::DEFAULT,
                )
                .await;
            let Some(item) = weak_item.upgrade() else {
                return;
            };
            if this.item.borrow().as_ref() != Some(&item) {
                return;
            }
            if let Ok(info) = info {
                let t = |a: &str| info.attribute_uint64(a) as i64;
                this.created
                    .set_text(&if info.has_attribute("time::created") {
                        fmt_date_time(t("time::created"))
                    } else {
                        "—".into()
                    });
                this.modified.set_text(&fmt_date_time(t("time::modified")));
                this.perms.set_text(&perm_string(
                    info.attribute_uint32("unix::mode"),
                    info.file_type(),
                ));
                this.owner.set_text(
                    &info
                        .attribute_string("owner::user")
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| "—".into()),
                );
            }
            if item.content_type().starts_with("image/") {
                let tex = quick_look::load_texture(&file, 240).await;
                if this.item.borrow().as_ref() == Some(&item) {
                    this.big.replace(tex);
                    this.icon.queue_draw();
                }
            }
        });
    }
}

pub fn perm_string(mode: u32, ft: gio::FileType) -> String {
    let mut s = String::with_capacity(10);
    s.push(match ft {
        gio::FileType::Directory => 'd',
        gio::FileType::SymbolicLink => 'l',
        _ => '-',
    });
    for shift in [6, 3, 0] {
        let b = (mode >> shift) & 7;
        s.push(if b & 4 != 0 { 'r' } else { '-' });
        s.push(if b & 2 != 0 { 'w' } else { '-' });
        s.push(if b & 1 != 0 { 'x' } else { '-' });
    }
    s
}

fn draw_big_icon(
    c: &Canvas,
    s: &gtk::Snapshot,
    w: f32,
    h: f32,
    item: &Weak<RefCell<Option<FileItem>>>,
    big: &Weak<RefCell<Option<gdk::Texture>>>,
) {
    let Some(item) = item.upgrade().and_then(|i| i.borrow().clone()) else {
        return;
    };
    let tex = big
        .upgrade()
        .and_then(|b| b.borrow().clone())
        .or_else(|| item.thumb());
    if let Some(tex) = tex {
        let (tw, th) = (tex.width() as f32, tex.height() as f32);
        let k = (w / tw).min(h / th).min(2.0);
        let (iw, ih) = (tw * k, th * k);
        let r = graphene::Rect::new((w - iw) / 2.0, (h - ih) / 2.0, iw, ih);
        let rr = gsk::RoundedRect::from_rect(r, 6.0);
        s.append_outset_shadow(
            &rr,
            &gdk::RGBA::new(0.0, 0.0, 0.0, 0.25),
            0.0,
            2.0,
            0.0,
            6.0,
        );
        s.push_rounded_clip(&rr);
        s.append_texture(&tex, &r);
        s.pop();
        return;
    }
    if item.is_dir() {
        let fw = 112.0;
        s.translate(&graphene::Point::new(
            (w - fw) / 2.0,
            (h - icons::folder_height(fw)) / 2.0,
        ));
        icons::folder(s, fw);
    } else {
        let pw = 92.0;
        s.translate(&graphene::Point::new((w - pw) / 2.0, (h - 116.0) / 2.0));
        s.append_node(icons::page(c, pw, &icons::badge_for(&item.name())));
    }
}
