pub mod column_view;
pub mod icon_view;
pub mod list_view;
pub mod quick_look;

use crate::i18n::trf;
use crate::model::FileItem;
use crate::widgets::{FileTile, Mode};
use crate::window::WeakWin;
use gtk::{gdk, gio, glib, prelude::*};
use std::cell::RefCell;
use std::rc::Rc;

thread_local! {
    /// Arquivos sendo arrastados a partir desta janela (para não soltar
    /// uma pasta nela mesma nem abri-la com a "mola").
    static DRAGGING: RefCell<Vec<gio::File>> = const { RefCell::new(Vec::new()) };
}

fn is_dragging(f: &gio::File) -> bool {
    DRAGGING.with(|d| d.borrow().iter().any(|g| g.equal(f) || f.has_prefix(g)))
}

/// Ação sugerida ao soltar: `Ctrl` copia, o resto move (o destino ainda
/// decide copiar se for outro sistema de arquivos).
pub fn drop_action(t: &gtk::DropTarget) -> gdk::DragAction {
    if t.current_event_state()
        .contains(gdk::ModifierType::CONTROL_MASK)
    {
        gdk::DragAction::COPY
    } else {
        gdk::DragAction::MOVE
    }
}

/// Alvo de soltura para arquivos com a ação acompanhando o `Ctrl`.
pub fn file_drop_target() -> gtk::DropTarget {
    let target = gtk::DropTarget::new(
        gdk::FileList::static_type(),
        gdk::DragAction::COPY | gdk::DragAction::MOVE,
    );
    target.connect_motion(|t, _, _| drop_action(t));
    target
}

/// Fábrica de células com `FileTile`: vincula item, seleção, arrastar/soltar
/// e pastas com "mola" (segurar um arquivo sobre a pasta por 700 ms a abre).
pub fn tile_factory(mode: Mode, win: WeakWin) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(move |_, obj| {
        let li = obj.downcast_ref::<gtk::ListItem>().expect("ListItem");
        let tile = FileTile::new(mode);
        li.set_child(Some(&tile));
        let t = tile.downgrade();
        li.connect_selected_notify(move |li| {
            if let Some(t) = t.upgrade() {
                t.set_selected(li.is_selected());
            }
        });
        attach_dnd(&tile, &win);
        attach_context_menu(&tile, li, &win);
    });
    factory.connect_bind(|_, obj| {
        let li = obj.downcast_ref::<gtk::ListItem>().expect("ListItem");
        let (Some(tile), Some(item)) = (
            li.child().and_downcast::<FileTile>(),
            li.item().and_downcast::<FileItem>(),
        ) else {
            return;
        };
        tile.bind(&item, li.position());
        tile.set_selected(li.is_selected());
    });
    factory.connect_unbind(|_, obj| {
        let li = obj.downcast_ref::<gtk::ListItem>().expect("ListItem");
        if let Some(tile) = li.child().and_downcast::<FileTile>() {
            tile.unbind();
        }
    });
    factory
}

fn attach_dnd(tile: &FileTile, win: &WeakWin) {
    let src = gtk::DragSource::new();
    src.set_actions(gdk::DragAction::COPY | gdk::DragAction::MOVE);
    let (t, w) = (tile.downgrade(), win.clone());
    src.connect_prepare(move |src, _, _| {
        let tile = t.upgrade()?;
        let item = tile.item()?;
        let win = w.upgrade()?;
        let files = win.drag_files_for(&item);
        if files.is_empty() {
            return None;
        }
        let paintable = gtk::WidgetPaintable::new(Some(&tile));
        let r = tile.icon_rect();
        src.set_icon(
            Some(&paintable),
            (r.x() + r.width() / 2.0) as i32,
            (r.y() + r.height() / 2.0) as i32,
        );
        let provider =
            gdk::ContentProvider::for_value(&gdk::FileList::from_array(&files).to_value());
        DRAGGING.with(|d| *d.borrow_mut() = files);
        Some(provider)
    });
    src.connect_drag_end(|_, _, _| DRAGGING.with(|d| d.borrow_mut().clear()));
    tile.add_controller(src);

    let target = file_drop_target();
    let spring: Rc<RefCell<Option<glib::SourceId>>> = Rc::default();
    let t = tile.downgrade();
    target.connect_accept(move |_, _| {
        t.upgrade()
            .and_then(|t| t.item())
            .is_some_and(|i| i.is_dir() && !is_dragging(&i.real_file()))
    });
    let (t, w, sp) = (tile.downgrade(), win.clone(), spring.clone());
    target.connect_enter(move |target, _, _| {
        if let Some(tile) = t.upgrade() {
            tile.set_drop_hover(true);
            let (t2, w2) = (tile.downgrade(), w.clone());
            let sp2 = sp.clone();
            let id =
                glib::timeout_add_local_once(std::time::Duration::from_millis(700), move || {
                    sp2.take();
                    if let (Some(tile), Some(win)) = (t2.upgrade(), w2.upgrade()) {
                        if let Some(item) = tile.item() {
                            tile.set_drop_hover(false);
                            win.navigate(&item.real_file(), true);
                        }
                    }
                });
            if let Some(old) = sp.replace(Some(id)) {
                old.remove();
            }
        }
        drop_action(target)
    });
    let (t, sp) = (tile.downgrade(), spring.clone());
    target.connect_leave(move |_| {
        if let Some(id) = sp.take() {
            id.remove();
        }
        if let Some(t) = t.upgrade() {
            t.set_drop_hover(false);
        }
    });
    let (t, w) = (tile.downgrade(), win.clone());
    target.connect_drop(move |target, value, _, _| {
        if let Some(id) = spring.take() {
            id.remove();
        }
        let (Some(tile), Some(win)) = (t.upgrade(), w.upgrade()) else {
            return false;
        };
        tile.set_drop_hover(false);
        let (Some(item), Ok(list)) = (tile.item(), value.get::<gdk::FileList>()) else {
            return false;
        };
        win.drop_files(
            list.files(),
            &item.real_file(),
            target.current_event_state(),
        );
        true
    });
    tile.add_controller(target);
}

fn attach_context_menu(tile: &FileTile, li: &gtk::ListItem, win: &WeakWin) {
    let click = gtk::GestureClick::new();
    click.set_button(gdk::BUTTON_SECONDARY);
    let (t, w, li) = (tile.downgrade(), win.clone(), li.downgrade());
    click.connect_pressed(move |g, _, x, y| {
        let (Some(tile), Some(win), Some(li)) = (t.upgrade(), w.upgrade(), li.upgrade()) else {
            return;
        };
        g.set_state(gtk::EventSequenceState::Claimed);
        win.context_menu(&tile, li.position(), x, y);
    });
    tile.add_controller(click);
}

const MONTHS: [&str; 12] = [
    "jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez",
];
const MONTHS_EN: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

fn month(d: &glib::DateTime) -> &'static str {
    let i = (d.month() as usize).saturating_sub(1) % 12;
    if crate::i18n::is_en() {
        MONTHS_EN[i]
    } else {
        MONTHS[i]
    }
}

/// "Hoje, 07:12", "Ontem, 22:40" ou "26 nov 2026".
pub fn fmt_date(unix: i64) -> String {
    let (Ok(d), Ok(now)) = (
        glib::DateTime::from_unix_local(unix),
        glib::DateTime::now_local(),
    ) else {
        return "—".into();
    };
    let day = |x: &glib::DateTime| (x.year(), x.day_of_year());
    let hm = format!("{:02}:{:02}", d.hour(), d.minute());
    if day(&d) == day(&now) {
        return trf("Hoje, {}", &[&hm]);
    }
    if now
        .add_days(-1)
        .map(|y| day(&y) == day(&d))
        .unwrap_or(false)
    {
        return trf("Ontem, {}", &[&hm]);
    }
    format!("{} {} {}", d.day_of_month(), month(&d), d.year())
}

pub fn fmt_date_time(unix: i64) -> String {
    match glib::DateTime::from_unix_local(unix) {
        Ok(d) => format!(
            "{} {} {}, {:02}:{:02}",
            d.day_of_month(),
            month(&d),
            d.year(),
            d.hour(),
            d.minute()
        ),
        Err(_) => "—".into(),
    }
}

/// "214 KB", "3,8 MB", "128,4 GB".
pub fn fmt_size(n: u64) -> String {
    const U: [&str; 5] = ["bytes", "KB", "MB", "GB", "TB"];
    if n < 1000 {
        return format!("{n} {}", if n == 1 { "byte" } else { "bytes" });
    }
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1000.0 && i < U.len() - 1 {
        v /= 1000.0;
        i += 1;
    }
    if i == 1 {
        format!("{} KB", v.round() as u64)
    } else {
        let s = format!("{:.1} {}", v, U[i]);
        if crate::i18n::is_en() {
            s
        } else {
            s.replace('.', ",")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(fmt_size(2), "2 bytes");
        assert_eq!(fmt_size(214_000), "214 KB");
        assert_eq!(fmt_size(3_800_000), "3,8 MB");
        assert_eq!(fmt_size(128_400_000_000), "128,4 GB");
    }
}
