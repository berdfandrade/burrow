//! Lista: `gtk::ColumnView` (Nome, Modificado, Tamanho, Tipo) com linhas
//! zebradas de 30 px e ordenação pelos cabeçalhos.

use super::{fmt_date, fmt_size, tile_factory};
use crate::model::{sort, FileItem};
use crate::widgets::Mode;
use crate::window::WeakWin;
use gtk::prelude::*;

fn text_column(title: &str, width: i32, text: fn(&FileItem) -> String) -> gtk::ColumnViewColumn {
    let f = gtk::SignalListItemFactory::new();
    f.connect_setup(|_, obj| {
        let li = obj.downcast_ref::<gtk::ListItem>().expect("ListItem");
        let l = gtk::Label::builder()
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        l.add_css_class("sub");
        li.set_child(Some(&l));
    });
    f.connect_bind(move |_, obj| {
        let li = obj.downcast_ref::<gtk::ListItem>().expect("ListItem");
        if let (Some(l), Some(item)) = (
            li.child().and_downcast::<gtk::Label>(),
            li.item().and_downcast::<FileItem>(),
        ) {
            l.set_text(&text(&item));
        }
    });
    let col = gtk::ColumnViewColumn::new(Some(title), Some(f));
    col.set_fixed_width(width);
    col.set_resizable(true);
    col
}

pub fn new(win: &WeakWin) -> (gtk::ScrolledWindow, gtk::ColumnView) {
    let view = gtk::ColumnView::new(None::<gtk::MultiSelection>);
    view.add_css_class("file-list");
    view.set_reorderable(false);
    view.set_enable_rubberband(true);

    let name = gtk::ColumnViewColumn::new(Some("Nome"), Some(tile_factory(Mode::Row, win.clone())));
    name.set_expand(true);
    name.set_resizable(true);
    name.set_sorter(Some(&sort::by_name()));
    view.append_column(&name);

    let date = text_column("Modificado", 160, |i| fmt_date(i.mtime()));
    date.set_sorter(Some(&sort::by_number("mtime")));
    view.append_column(&date);

    let size = text_column("Tamanho", 90, |i| {
        if i.is_dir() {
            "—".into()
        } else {
            fmt_size(i.size())
        }
    });
    size.set_sorter(Some(&sort::by_number("size")));
    view.append_column(&size);

    let kind = text_column("Tipo", 140, |i| i.kind());
    kind.set_sorter(Some(&sort::by_kind()));
    view.append_column(&kind);

    view.sort_by_column(Some(&name), gtk::SortType::Ascending);

    let w = win.clone();
    view.connect_activate(move |_, pos| {
        if let Some(win) = w.upgrade() {
            win.activate_position(pos);
        }
    });
    let scroller = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&view)
        .vexpand(true)
        .build();
    (scroller, view)
}
