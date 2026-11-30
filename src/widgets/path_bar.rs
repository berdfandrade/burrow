//! Barra de caminho do rodapé: segmentos clicáveis; `Ctrl+L` vira campo de texto.

use gtk::{gio, glib, prelude::*};
use std::cell::RefCell;
use std::rc::Rc;

type GoFn = Box<dyn Fn(gio::File)>;

#[derive(Clone)]
pub struct PathBar {
    pub root: gtk::Stack,
    crumbs: gtk::Box,
    entry: gtk::Entry,
    on_go: Rc<RefCell<Option<GoFn>>>,
}

impl PathBar {
    pub fn new() -> Self {
        let crumbs = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        crumbs.add_css_class("crumbs");
        let scroller = gtk::ScrolledWindow::builder()
            .vscrollbar_policy(gtk::PolicyType::Never)
            .hscrollbar_policy(gtk::PolicyType::External)
            .child(&crumbs)
            .build();
        let entry = gtk::Entry::new();
        entry.add_css_class("path-entry");
        let root = gtk::Stack::new();
        root.add_css_class("path-bar");
        root.add_named(&scroller, Some("crumbs"));
        root.add_named(&entry, Some("entry"));
        root.set_transition_type(gtk::StackTransitionType::Crossfade);
        root.set_transition_duration(100);

        let on_go: Rc<RefCell<Option<GoFn>>> = Rc::default();
        let go = on_go.clone();
        let r = root.clone();
        entry.connect_activate(move |e| {
            let text = e.text().trim().to_string();
            let text = match text.strip_prefix('~') {
                Some(rest) => format!("{}{}", glib::home_dir().display(), rest),
                None => text,
            };
            r.set_visible_child_name("crumbs");
            if let Some(cb) = go.borrow().as_ref() {
                cb(gio::File::for_parse_name(&text));
            }
        });
        let keys = gtk::EventControllerKey::new();
        let r = root.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gtk::gdk::Key::Escape {
                r.set_visible_child_name("crumbs");
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        entry.add_controller(keys);
        let focus = gtk::EventControllerFocus::new();
        let r = root.clone();
        focus.connect_leave(move |_| r.set_visible_child_name("crumbs"));
        entry.add_controller(focus);

        Self {
            root,
            crumbs,
            entry,
            on_go,
        }
    }

    pub fn connect_go(&self, f: impl Fn(gio::File) + 'static) {
        self.on_go.replace(Some(Box::new(f)));
    }

    /// Mostra o caminho de `location`; `title` é o nome de locais virtuais.
    pub fn set(&self, location: &gio::File, title: &str, selected: Option<&str>) {
        while let Some(c) = self.crumbs.first_child() {
            self.crumbs.remove(&c);
        }
        let mut chain = Vec::new();
        if location.path().is_some() {
            let mut cur = Some(location.clone());
            while let Some(f) = cur {
                cur = f.parent();
                chain.push(f);
            }
            chain.reverse();
        } else {
            chain.push(location.clone());
        }
        let last = chain.len().saturating_sub(1);
        for (i, f) in chain.iter().enumerate() {
            if i > 0 {
                self.sep();
            }
            let label = if location.path().is_none() {
                title.to_string()
            } else if f.parent().is_none() {
                "/".to_string()
            } else {
                f.basename()
                    .map(|b| b.to_string_lossy().to_string())
                    .unwrap_or_default()
            };
            let b = gtk::Button::with_label(&label);
            b.add_css_class("crumb");
            if i == last && selected.is_none() {
                b.add_css_class("current");
            }
            let go = self.on_go.clone();
            let f = f.clone();
            b.connect_clicked(move |_| {
                if let Some(cb) = go.borrow().as_ref() {
                    cb(f.clone());
                }
            });
            self.crumbs.append(&b);
        }
        if let Some(sel) = selected {
            self.sep();
            let l = gtk::Label::new(Some(sel));
            l.add_css_class("crumb-sel");
            self.crumbs.append(&l);
        }
        let text = if location.path().is_some() {
            location.parse_name().to_string()
        } else {
            location.uri().to_string()
        };
        self.entry.set_text(&text);
    }

    fn sep(&self) {
        let s = gtk::Label::new(Some("›"));
        s.add_css_class("crumb-sep");
        self.crumbs.append(&s);
    }

    pub fn edit(&self) {
        self.root.set_visible_child_name("entry");
        self.entry.grab_focus();
        self.entry.select_region(0, -1);
    }
}
