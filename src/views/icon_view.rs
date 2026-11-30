//! Grade de ícones: `gtk::GridView` virtualizado com laço (rubberband).

use super::tile_factory;
use crate::widgets::Mode;
use crate::window::WeakWin;
use gtk::{gdk, prelude::*};

pub fn new(sel: &gtk::MultiSelection, win: &WeakWin) -> (gtk::ScrolledWindow, gtk::GridView) {
    let grid = gtk::GridView::new(
        Some(sel.clone()),
        Some(tile_factory(Mode::Grid, win.clone())),
    );
    grid.set_max_columns(16);
    grid.set_enable_rubberband(true);
    grid.add_css_class("icon-grid");
    let w = win.clone();
    grid.connect_activate(move |_, pos| {
        if let Some(win) = w.upgrade() {
            win.activate_position(pos);
        }
    });
    let scroller = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&grid)
        .vexpand(true)
        .build();
    // O GTK 4.14 mantém `max_columns × 32` widgets vivos na grade: com 64
    // eram 2.049 (escondidos), e a acessibilidade (AT-SPI) percorria todos a
    // cada mudança — 10 mil arquivos levavam 3,5 s para listar. O limite
    // acompanha a largura real, então nunca corta colunas que caberiam.
    let g = grid.downgrade();
    scroller.hadjustment().connect_page_size_notify(move |_| {
        if let Some(g) = g.upgrade() {
            fit_columns(&g);
        }
    });
    fit_columns(&grid);
    attach_background(&grid, sel, win);
    (scroller, grid)
}

/// Ajusta `max_columns` ao que cabe na largura atual (chamar ao mudar o zoom).
pub fn fit_columns(grid: &gtk::GridView) {
    let width = grid
        .parent()
        .and_downcast::<gtk::ScrolledWindow>()
        .map(|s| s.hadjustment().page_size())
        .filter(|w| *w > 0.0)
        .unwrap_or(1920.0) as f32;
    let cols = (width / crate::widgets::file_tile::grid_cell_width().max(1.0)).floor() as u32;
    let cols = cols.clamp(1, 64);
    if grid.max_columns() != cols {
        grid.set_max_columns(cols);
    }
}

/// Clique no vazio limpa a seleção; soltar arquivos no vazio = pasta atual;
/// botão direito no vazio = menu da pasta.
pub fn attach_background(view: &impl IsA<gtk::Widget>, sel: &gtk::MultiSelection, win: &WeakWin) {
    let view = view.as_ref();
    let click = gtk::GestureClick::new();
    click.set_button(0);
    let s = sel.clone();
    let w = win.clone();
    let v = view.downgrade();
    click.connect_pressed(move |g, _, x, y| {
        let Some(view) = v.upgrade() else { return };
        let hit = view.pick(x, y, gtk::PickFlags::DEFAULT);
        let on_item = hit.is_some_and(|h| {
            h.ancestor(crate::widgets::FileTile::static_type())
                .is_some()
                || h.type_().name().contains("Row")
                || h.type_().name().contains("Cell")
        });
        if on_item {
            return;
        }
        if g.current_button() == gdk::BUTTON_SECONDARY {
            if let Some(win) = w.upgrade() {
                win.background_menu(&view, x, y);
            }
        } else {
            s.unselect_all();
        }
    });
    view.add_controller(click);

    let target = gtk::DropTarget::new(
        gdk::FileList::static_type(),
        gdk::DragAction::COPY | gdk::DragAction::MOVE,
    );
    let w = win.clone();
    target.connect_drop(move |t, value, _, _| {
        let (Some(win), Ok(list)) = (w.upgrade(), value.get::<gdk::FileList>()) else {
            return false;
        };
        match win.location() {
            Some(dest) => {
                win.drop_files(list.files(), &dest, t.current_event_state());
                true
            }
            None => false,
        }
    });
    view.add_controller(target);
}
