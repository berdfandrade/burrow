//! Janela principal: monta o layout do design (CSD própria, barra lateral,
//! header, conteúdo, rodapé), coordena navegação/histórico, atalhos,
//! operações de arquivo e as animações de camada (voos, partículas).

use crate::anim::particles::{FlightSpec, FxLayer};
use crate::config::{self, ACCENTS};
use crate::i18n::{tr, trf};
use crate::icons;
use crate::model::{DirEvent, Directory, FileItem};
use crate::ops::file_ops::{self, Transfer, Undone};
use crate::ops::tags;
use crate::theme;
use crate::views::{
    column_view::ColumnBrowser, fmt_size, icon_view, list_view, quick_look::QuickLook,
};
use crate::widgets::{
    empty_state::{EmptyState, State as Empty},
    file_tile::{self, live_tiles, tile_for},
    path_bar::PathBar,
    progress::LiquidProgress,
    sidebar::{self, Place, Sidebar},
    Canvas, FileTile, Mode,
};
use gtk::{gdk, gio, glib, graphene, prelude::*};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum View {
    Icons,
    List,
    Columns,
}

impl View {
    fn name(self) -> &'static str {
        match self {
            View::Icons => "icons",
            View::List => "list",
            View::Columns => "columns",
        }
    }
    fn from_name(s: &str) -> Self {
        match s {
            "list" => View::List,
            "columns" => View::Columns,
            _ => View::Icons,
        }
    }
}

const KONAMI: [gdk::Key; 10] = [
    gdk::Key::Up,
    gdk::Key::Up,
    gdk::Key::Down,
    gdk::Key::Down,
    gdk::Key::Left,
    gdk::Key::Right,
    gdk::Key::Left,
    gdk::Key::Right,
    gdk::Key::b,
    gdk::Key::a,
];

pub struct Inner {
    window: gtk::ApplicationWindow,
    root: gtk::Overlay,
    sidebar: Sidebar,
    title: gtk::Label,
    back_btn: gtk::Button,
    fwd_btn: gtk::Button,
    view_btns: Vec<(View, gtk::ToggleButton)>,
    search: gtk::Text,
    search_box: gtk::Box,
    search_rev: gtk::Revealer,
    more: gtk::MenuButton,
    stack: gtk::Stack,
    grid: gtk::GridView,
    list: gtk::ColumnView,
    columns: ColumnBrowser,
    empty: EmptyState,
    /// Criada no primeiro uso (economiza ~10 ms na partida).
    quick: std::cell::OnceCell<QuickLook>,
    /// Um FLIP de reorganização já está agendado para o próximo layout.
    flip_pending: Cell<bool>,
    fx: FxLayer,
    progress: LiquidProgress,
    path_bar: PathBar,
    status: gtk::Label,
    dir: Directory,
    filter: gtk::CustomFilter,
    sorted: gtk::SortListModel,
    sel: gtk::MultiSelection,
    history: RefCell<Vec<gio::File>>,
    future: RefCell<Vec<gio::File>>,
    location: RefCell<Option<gio::File>>,
    view: Cell<View>,
    show_hidden: Cell<bool>,
    query: RefCell<String>,
    tag_filter: Cell<u8>,
    free: RefCell<String>,
    col_sel: RefCell<Option<FileItem>>,
    typeahead: RefCell<(String, i64)>,
    konami: RefCell<Vec<gdk::Key>>,
    cut: RefCell<Option<Vec<gio::File>>>,
    pending_select: RefCell<Option<gio::File>>,
    flash_until: Cell<i64>,
}

#[derive(Clone)]
pub struct Win(Rc<Inner>);

#[derive(Clone)]
pub struct WeakWin(Weak<Inner>);

impl WeakWin {
    pub fn upgrade(&self) -> Option<Win> {
        self.0.upgrade().map(Win)
    }
}

fn tb_button(d: &'static str, tip: &str, size: i32) -> gtk::Button {
    let b = gtk::Button::builder()
        .child(&Canvas::icon(d, size, 1.9))
        .tooltip_text(tip)
        .build();
    b.add_css_class("tb");
    b
}

fn seg_button(d: &'static str, tip: &str) -> gtk::ToggleButton {
    let b = gtk::ToggleButton::builder()
        .child(&Canvas::icon(d, 16, 1.8))
        .tooltip_text(tip)
        .build();
    b.add_css_class("seg");
    b
}

fn dots_icon() -> Canvas {
    let c = Canvas::new(17, 17);
    c.add_css_class("icon");
    c.set_draw(|c, s, w, h| {
        let col = c.color();
        for x in [5.0f32, 12.0, 19.0] {
            file_tile::dot(s, (w - 17.0) / 2.0 + x * 17.0 / 24.0, h / 2.0, 1.4, &col);
        }
    });
    c
}

/// Arquivo "ponto": uma folha com um ponto antes, como em `.config`.
fn hidden_icon() -> Canvas {
    const PAGE: &str = "M10 4h6l4 4v12H10zM16 4v4h4";
    let c = Canvas::new(17, 17);
    c.add_css_class("icon");
    c.set_can_target(false);
    c.set_draw(|c, s, w, h| {
        let col = c.color();
        let (x0, y0) = (((w - 17.0) / 2.0).round(), ((h - 17.0) / 2.0).round());
        s.save();
        s.translate(&graphene::Point::new(x0, y0));
        icons::stroke(s, PAGE, 17.0, &col, 1.9);
        s.restore();
        let k = 17.0 / 24.0;
        file_tile::dot(s, x0 + 5.0 * k, y0 + 18.0 * k, 1.6, &col);
    });
    c
}

/// Nome amigável de um local (título do header e da barra de caminho).
pub fn display_title(f: &gio::File) -> String {
    match f.uri_scheme().as_deref() {
        Some("trash") => return tr("Lixeira").into(),
        Some("recent") => return tr("Recentes").into(),
        Some("network") => return tr("Rede").into(),
        _ => {}
    }
    match f.path() {
        Some(p) if p == glib::home_dir() => glib::user_name().to_string_lossy().into(),
        Some(p) if p == std::path::Path::new("/") => tr("Sistema de arquivos").into(),
        _ => f
            .basename()
            .map(|b| b.to_string_lossy().into_owned())
            .unwrap_or_else(|| f.uri().to_string()),
    }
}

impl Win {
    pub fn new(app: &gtk::Application, initial: Option<gio::File>) -> Self {
        tags::init();
        let cfg = config::get();
        file_tile::set_zoom(cfg.zoom);
        let inner = Rc::new_cyclic(|weak: &Weak<Inner>| build(app, WeakWin(weak.clone()), &cfg));
        let win = Win(inner);
        // O estado vive enquanto a janela viver: o closure (dono de uma
        // referência forte) é liberado quando a janela é destruída.
        let keep = win.clone();
        win.0.window.connect_destroy(move |_| {
            let _ = &keep;
        });
        win.wire(&cfg);
        if let Ok(path) = std::env::var("BURROW_SHOT") {
            win.schedule_shot(path);
        }
        if std::env::var_os("BURROW_PERF").is_some() {
            perf::install(&win);
        }
        win.set_view(View::from_name(&cfg.view), false);
        match initial {
            Some(f) => win.open_location(f),
            None => win.navigate(&gio::File::for_path(glib::home_dir()), false),
        }
        win
    }

    /// Abre uma pasta; se for um arquivo (ex.: "Mostrar na pasta" do
    /// navegador), abre a pasta dele com o arquivo selecionado.
    fn open_location(&self, file: gio::File) {
        let w = self.weak();
        glib::spawn_future_local(async move {
            let is_dir = file
                .query_info_future(
                    "standard::type",
                    gio::FileQueryInfoFlags::NONE,
                    glib::Priority::DEFAULT,
                )
                .await
                .map_or(true, |i| i.file_type() == gio::FileType::Directory);
            let Some(win) = w.upgrade() else { return };
            match file.parent().filter(|_| !is_dir) {
                Some(parent) => win.reveal(&parent, file),
                None => win.navigate(&file, false),
            }
        });
    }

    fn reveal(&self, parent: &gio::File, file: gio::File) {
        self.0.pending_select.replace(Some(file.clone()));
        self.navigate(parent, false);
        if self.0.view.get() == View::Columns {
            self.reveal_in_columns(file, 25);
        }
    }

    fn reveal_in_columns(&self, file: gio::File, tries: u32) {
        if self.0.columns.select_file(&file) || tries == 0 {
            return;
        }
        let w = self.weak();
        glib::timeout_add_local_once(std::time::Duration::from_millis(40), move || {
            if let Some(win) = w.upgrade() {
                win.reveal_in_columns(file, tries - 1);
            }
        });
    }

    /// Diagnóstico: `BURROW_SHOT=arquivo.png` renderiza a janela (via GSK)
    /// depois de 1,5 s e sai. `BURROW_SHOT_VIEW=list|columns|preview` muda
    /// a visualização antes; `lang` troca para inglês (reiniciando).
    fn schedule_shot(&self, path: String) {
        let w = self.weak();
        let step = std::env::var("BURROW_SHOT_VIEW").unwrap_or_default();
        glib::timeout_add_local_once(std::time::Duration::from_millis(900), move || {
            let Some(win) = w.upgrade() else { return };
            match step.as_str() {
                "menu" => {
                    win.set_view(View::Icons, false);
                    win.0.more.popup();
                }
                // Troca para inglês (reinicia; a nova instância repete o
                // passo, já em inglês, e tira a captura).
                "lang" => {
                    win.set_view(View::Icons, false);
                    let _ = WidgetExt::activate_action(
                        &win.0.window,
                        "win.lang",
                        Some(&"en".to_variant()),
                    );
                }
                "search" => {
                    win.set_view(View::Icons, false);
                    win.expand_search();
                }
                "zoom" => {
                    win.set_view(View::Icons, false);
                    let w2 = win.weak();
                    glib::timeout_add_local_once(
                        std::time::Duration::from_millis(300),
                        move || {
                            if let Some(win) = w2.upgrade() {
                                win.step_zoom(2);
                            }
                        },
                    );
                }
                "bgmenu" => {
                    win.set_view(View::Icons, false);
                    let w2 = win.weak();
                    glib::timeout_add_local_once(
                        std::time::Duration::from_millis(300),
                        move || {
                            if let Some(win) = w2.upgrade() {
                                let grid = win.0.grid.clone().upcast::<gtk::Widget>();
                                win.background_menu(&grid, 600.0, 400.0);
                            }
                        },
                    );
                }
                "context" => {
                    win.set_view(View::Icons, false);
                    let w2 = win.weak();
                    glib::timeout_add_local_once(
                        std::time::Duration::from_millis(300),
                        move || {
                            let Some(win) = w2.upgrade() else { return };
                            if let Some(t) =
                                live_tiles().into_iter().find(|t| t.mode() == Mode::Grid)
                            {
                                win.context_menu(&t, 0, 40.0, 40.0);
                            }
                        },
                    );
                }
                "columns" => {
                    win.set_view(View::Columns, false);
                    if let Ok(deep) = std::env::var("BURROW_SHOT_PATH") {
                        win.navigate(&gio::File::for_path(deep), true);
                        if let Some(n) = std::env::var("BURROW_SHOT_INDEX")
                            .ok()
                            .and_then(|s| s.parse().ok())
                        {
                            let c = win.0.columns.clone();
                            glib::timeout_add_local_once(
                                std::time::Duration::from_millis(400),
                                move || c.select_in_last(n),
                            );
                        }
                    }
                }
                "preview" => {
                    win.set_view(View::Icons, false);
                    if win.0.sel.n_items() > 0 {
                        let n = std::env::var("BURROW_SHOT_INDEX")
                            .ok()
                            .and_then(|s| s.parse().ok())
                            .unwrap_or(0);
                        win.select_position(n);
                        win.toggle_preview();
                    }
                }
                "list" => {
                    win.set_view(View::List, false);
                    win.shot_select();
                }
                // Filma (quadro a quadro) a lixeira comilona: arquivo.png vira
                // arquivo-00.png, arquivo-01.png… a cada quadro.
                "trash" | "trash-list" => {
                    let v = if step == "trash" {
                        View::Icons
                    } else {
                        View::List
                    };
                    win.set_view(v, false);
                    win.shot_select();
                    let (w2, path) = (win.weak(), path.clone());
                    glib::timeout_add_local_once(
                        std::time::Duration::from_millis(500),
                        move || {
                            let Some(win) = w2.upgrade() else { return };
                            win.trash_selection();
                            let Some(clock) = win.0.window.frame_clock() else {
                                return;
                            };
                            // Depois de pintar: o layout do quadro já está feito.
                            let n = std::cell::Cell::new(0u32);
                            let w3 = win.weak();
                            let id: Rc<RefCell<Option<glib::SignalHandlerId>>> = Rc::default();
                            let id2 = id.clone();
                            let h = clock.connect_after_paint(move |clock| {
                                let k = n.get();
                                if let Some(win) = w3.upgrade() {
                                    win.save_png(&path.replace(".png", &format!("-{k:02}.png")));
                                }
                                n.set(k + 1);
                                if k >= 45 {
                                    if let Some(h) = id2.take() {
                                        clock.disconnect(h);
                                    }
                                } else {
                                    // Mantém quadros vindo mesmo sem animação.
                                    clock.request_phase(gdk::FrameClockPhase::PAINT);
                                }
                            });
                            id.replace(Some(h));
                        },
                    );
                }
                _ => {
                    win.set_view(View::Icons, false);
                    win.shot_select();
                }
            }
            // "menu": popovers são superfícies próprias; deixa a janela
            // aberta para uma captura de tela externa.
            // Print estável: ignora o hover do ponteiro real sobre a janela
            // (limpo um pouco antes, para o estilo ser recalculado).
            fn clear_hover(w: &gtk::Widget) {
                w.unset_state_flags(gtk::StateFlags::PRELIGHT);
                let mut c = w.first_child();
                while let Some(x) = c {
                    clear_hover(&x);
                    c = x.next_sibling();
                }
            }
            let w3 = w.clone();
            glib::timeout_add_local_once(std::time::Duration::from_millis(700), move || {
                if let Some(win) = w3.upgrade() {
                    clear_hover(win.0.window.upcast_ref());
                }
            });
            let delay = if step.starts_with("trash") { 2000 } else { 900 };
            glib::timeout_add_local_once(std::time::Duration::from_millis(delay), move || {
                let Some(win) = w.upgrade() else { return };
                let wnd = &win.0.window;
                win.save_png(&path);
                // Menu "mais" ou o menu de contexto de um item (filho do tile).
                let ctx_pop = Some(win.0.root.clone()).into_iter().find_map(|t| {
                    let mut c = t.first_child();
                    while let Some(w) = c {
                        if let Ok(p) = w.clone().downcast::<gtk::Popover>() {
                            return Some(p);
                        }
                        c = w.next_sibling();
                    }
                    None
                });
                let open_pop = win.0.more.popover().filter(|p| p.is_visible()).or(ctx_pop);
                if let Some(pop) = open_pop.filter(|p| p.is_visible()) {
                    let pp = gtk::WidgetPaintable::new(Some(&pop));
                    let snap = gtk::Snapshot::new();
                    pp.snapshot(&snap, pop.width() as f64, pop.height() as f64);
                    if let (Some(node), Some(r)) = (snap.to_node(), pop.renderer()) {
                        let _ = r
                            .render_texture(node, None)
                            .save_to_png(path.replace(".png", "-menu.png"));
                    }
                    pop.popdown();
                }
                let wnd = wnd.clone();
                glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || {
                    wnd.close()
                });
            });
        });
    }

    /// Diagnóstico: renderiza a janela inteira (via GSK) num PNG.
    fn save_png(&self, path: &str) {
        let wnd = &self.0.window;
        let paintable = gtk::WidgetPaintable::new(Some(wnd));
        let snap = gtk::Snapshot::new();
        paintable.snapshot(&snap, wnd.width() as f64, wnd.height() as f64);
        if let (Some(node), Some(renderer)) = (snap.to_node(), wnd.renderer()) {
            if let Err(e) = renderer.render_texture(node, None).save_to_png(path) {
                eprintln!("shot {path}: {e}");
            }
        }
    }

    /// Diagnóstico: seleciona `BURROW_SHOT_INDEX` quando a pasta carregar.
    fn shot_select(&self) {
        let Some(n) = std::env::var("BURROW_SHOT_INDEX")
            .ok()
            .and_then(|s| s.parse::<u32>().ok())
        else {
            return;
        };
        let w = self.weak();
        glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || {
            if let Some(win) = w.upgrade() {
                win.select_position(n);
            }
        });
    }

    fn weak(&self) -> WeakWin {
        WeakWin(Rc::downgrade(&self.0))
    }

    pub fn present(&self) {
        self.0.window.present();
    }

    pub fn location(&self) -> Option<gio::File> {
        self.0.location.borrow().clone()
    }

    // ------------------------------------------------------------- ligações

    fn wire(&self, cfg: &config::Config) {
        let i = &self.0;
        i.show_hidden.set(cfg.show_hidden);
        i.columns.set_show_hidden(cfg.show_hidden);

        let w = self.weak();
        i.dir.set_before_change(move |removed, added| {
            if let Some(win) = w.upgrade() {
                win.before_change(removed, added);
            }
        });
        let w = self.weak();
        i.dir.set_listener(move |ev| {
            if let Some(win) = w.upgrade() {
                win.on_dir_event(ev);
            }
        });
        let w = self.weak();
        i.sorted.connect_items_changed(move |_, _, _, _| {
            if let Some(win) = w.upgrade() {
                perf::items(&win);
                win.refresh_status();
                win.refresh_empty();
            }
        });
        let w = self.weak();
        i.sel.connect_selection_changed(move |_, _, _| {
            if let Some(win) = w.upgrade() {
                win.refresh_status();
                win.refresh_path_selection();
            }
        });

        let w = self.weak();
        i.sidebar.connect_pick(move |place| {
            if let Some(win) = w.upgrade() {
                win.sidebar_pick(place);
            }
        });
        let w = self.weak();
        i.sidebar.connect_drop(move |files, place, mods| {
            let Some(win) = w.upgrade() else { return };
            if let Place::Location(f) = place {
                if f.uri_scheme().as_deref() == Some("trash") {
                    win.trash_files(files, Vec::new());
                } else {
                    win.drop_files(files, f, mods);
                }
            }
        });
        let w = self.weak();
        i.path_bar.connect_go(move |f| {
            if let Some(win) = w.upgrade() {
                win.navigate(&f, true);
            }
        });

        let w = self.weak();
        i.back_btn.connect_clicked(move |_| {
            if let Some(win) = w.upgrade() {
                win.go_back();
            }
        });
        let w = self.weak();
        i.fwd_btn.connect_clicked(move |_| {
            if let Some(win) = w.upgrade() {
                win.go_forward();
            }
        });
        for (v, b) in &i.view_btns {
            let (w, v) = (self.weak(), *v);
            b.connect_toggled(move |b| {
                if b.is_active() {
                    if let Some(win) = w.upgrade() {
                        win.set_view(v, true);
                    }
                }
            });
        }

        let w = self.weak();
        i.search.connect_changed(move |t| {
            let Some(win) = w.upgrade() else { return };
            let q = t.text().to_string();
            win.0.query.replace(q.to_lowercase());
            if q.is_empty() && win.0.dir.is_search() {
                win.0.dir.reload();
            }
            win.0.filter.changed(gtk::FilterChange::Different);
            win.refresh_empty();
        });
        let w = self.weak();
        i.search.connect_activate(move |t| {
            let Some(win) = w.upgrade() else { return };
            let q = t.text().to_string();
            if q.is_empty() {
                return;
            }
            if let Some(loc) = win.location() {
                win.0.title.set_text(&format!("Resultados para “{q}”"));
                file_tile::arm_entrance();
                win.0.dir.search(&loc, &q, win.0.show_hidden.get());
            }
        });

        let w = self.weak();
        theme::connect_changed(move || {
            if let Some(win) = w.upgrade() {
                // A fonte pode ter mudado: os textos cacheados são refeitos.
                file_tile::text_changed();
                win.redraw_all();
            }
        });

        // Ctrl+scroll na grade: zoom dos ícones. Rolagens finas (touchpad)
        // são acumuladas até um "dente" inteiro.
        let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        scroll.set_propagation_phase(gtk::PropagationPhase::Capture);
        let acc = std::rc::Rc::new(Cell::new(0.0f64));
        let w = self.weak();
        scroll.connect_scroll(move |c, _, dy| {
            if !c
                .current_event_state()
                .contains(gdk::ModifierType::CONTROL_MASK)
            {
                return glib::Propagation::Proceed;
            }
            let Some(win) = w.upgrade() else {
                return glib::Propagation::Proceed;
            };
            acc.set(acc.get() + dy);
            if acc.get().abs() >= 1.0 {
                win.step_zoom(if acc.get() < 0.0 { 1 } else { -1 });
                acc.set(0.0);
            }
            glib::Propagation::Stop
        });
        i.grid.add_controller(scroll);

        let click = gtk::GestureClick::new();
        let w = self.weak();
        click.connect_pressed(move |_, _, _, _| {
            if let Some(win) = w.upgrade() {
                win.expand_search();
            }
        });
        i.search_box.add_controller(click);
        let focus = gtk::EventControllerFocus::new();
        let w = self.weak();
        focus.connect_leave(move |_| {
            if let Some(win) = w.upgrade() {
                win.collapse_search();
            }
        });
        i.search.add_controller(focus);

        self.install_actions();
        self.install_keys();
    }

    fn install_actions(&self) {
        let i = &self.0;
        let group = gio::SimpleActionGroup::new();
        let add = |name: &str, f: fn(&Win)| {
            let a = gio::SimpleAction::new(name, None);
            let w = self.weak();
            a.connect_activate(move |_, _| {
                if let Some(win) = w.upgrade() {
                    f(&win);
                }
            });
            group.add_action(&a);
        };
        add("open", |w| w.open_selection());
        add("preview", |w| w.toggle_preview());
        add("rename", |w| w.rename_selection());
        add("copy", |w| w.copy_selection(false));
        add("cut", |w| w.copy_selection(true));
        add("paste", |w| w.paste());
        add("trash", |w| w.trash_selection());
        add("delete", |w| w.delete_selection());
        add("new-folder", |w| w.new_folder());
        add("terminal", |w| {
            if let Some(l) = w.location() {
                w.open_terminal(&l);
            }
        });
        add("terminal-at", |w| {
            let target = w
                .selection()
                .first()
                .filter(|i| i.is_dir())
                .map(|i| i.real_file())
                .or_else(|| w.location());
            if let Some(t) = target {
                w.open_terminal(&t);
            }
        });
        add("undo", |w| w.undo());

        let hidden = gio::SimpleAction::new_stateful(
            "toggle-hidden",
            None,
            &i.show_hidden.get().to_variant(),
        );
        let w = self.weak();
        hidden.connect_activate(move |a, _| {
            if let Some(win) = w.upgrade() {
                win.toggle_hidden();
                a.set_state(&win.0.show_hidden.get().to_variant());
            }
        });
        group.add_action(&hidden);

        let accent = gio::SimpleAction::new_stateful(
            "accent",
            Some(glib::VariantTy::STRING),
            &config::get().accent.to_variant(),
        );
        let w = self.weak();
        accent.connect_activate(move |a, p| {
            let Some(hex) = p.and_then(|p| p.get::<String>()) else {
                return;
            };
            theme::set_accent(&hex);
            a.set_state(&hex.to_variant());
            if let Some(win) = w.upgrade() {
                win.redraw_all();
            }
        });
        group.add_action(&accent);

        let theme_action = gio::SimpleAction::new_stateful(
            "theme",
            Some(glib::VariantTy::STRING),
            &config::get().theme.to_variant(),
        );
        let acc = accent.clone();
        theme_action.connect_activate(move |a, p| {
            let Some(id) = p.and_then(|p| p.get::<String>()) else {
                return;
            };
            theme::set_theme(&id);
            a.set_state(&id.to_variant());
            acc.set_state(&config::get().accent.to_variant());
        });
        group.add_action(&theme_action);

        let open_themes = gio::SimpleAction::new("open-themes", None);
        let w = self.weak();
        open_themes.connect_activate(move |_, _| {
            let w = w.clone();
            glib::spawn_future_local(async move {
                let dir = theme::ensure_themes_dir().await;
                if let Some(win) = w.upgrade() {
                    win.navigate(&dir, true);
                    win.flash(tr(
                        "Edite ou copie um .theme aqui — o Burrow recarrega ao salvar",
                    ));
                }
            });
        });
        group.add_action(&open_themes);

        // Fonte: "" = do sistema; o diálogo do GTK escolhe a família.
        let font = gio::SimpleAction::new_stateful(
            "font",
            Some(glib::VariantTy::STRING),
            &config::get().font.to_variant(),
        );
        let w = self.weak();
        font.connect_activate(move |a, p| {
            let (Some(win), Some(f)) = (w.upgrade(), p.and_then(|p| p.get::<String>())) else {
                return;
            };
            win.set_font(Some(f.as_str()).filter(|f| !f.is_empty()), None);
            a.set_state(&config::get().font.to_variant());
        });
        group.add_action(&font);

        let choose_font = gio::SimpleAction::new("choose-font", None);
        let w = self.weak();
        let fa = font.clone();
        choose_font.connect_activate(move |_, _| {
            let Some(win) = w.upgrade() else { return };
            let dialog = gtk::FontDialog::builder()
                .title(tr("Fonte do Burrow"))
                .build();
            let w = win.weak();
            let fa = fa.clone();
            glib::spawn_future_local(async move {
                let parent = w.upgrade().map(|w| w.0.window.clone());
                let Ok(family) = dialog
                    .choose_family_future(parent.as_ref(), None::<&gtk::pango::FontFamily>)
                    .await
                else {
                    return; // cancelado
                };
                if let Some(win) = w.upgrade() {
                    win.set_font(Some(family.name().as_str()), None);
                    fa.set_state(&config::get().font.to_variant());
                }
            });
        });
        group.add_action(&choose_font);

        // Idioma: vale desde a partida (textos do GTK e do sistema
        // também), então o Burrow reabre na mesma pasta.
        let lang = gio::SimpleAction::new_stateful(
            "lang",
            Some(glib::VariantTy::STRING),
            &config::get().lang.to_variant(),
        );
        let w = self.weak();
        lang.connect_activate(move |a, p| {
            let (Some(win), Some(id)) = (w.upgrade(), p.and_then(|p| p.get::<String>())) else {
                return;
            };
            if id == config::get().lang {
                return;
            }
            a.set_state(&id.to_variant());
            config::update(|c| c.lang = id);
            if let Some(app) = win.0.window.application() {
                crate::restart(&app, win.location());
            }
        });
        group.add_action(&lang);

        let text_scale = gio::SimpleAction::new_stateful(
            "text-scale",
            Some(glib::VariantTy::STRING),
            &scale_id(config::get().text_scale).to_variant(),
        );
        let w = self.weak();
        text_scale.connect_activate(move |a, p| {
            let (Some(win), Some(k)) = (
                w.upgrade(),
                p.and_then(|p| p.get::<String>())
                    .and_then(|k| k.parse::<f32>().ok()),
            ) else {
                return;
            };
            let font = config::get().font;
            win.set_font(Some(font.as_str()).filter(|f| !f.is_empty()), Some(k));
            a.set_state(&scale_id(k).to_variant());
        });
        group.add_action(&text_scale);

        let tag = gio::SimpleAction::new("tag", Some(glib::VariantTy::BYTE));
        let w = self.weak();
        tag.connect_activate(move |_, p| {
            if let (Some(win), Some(t)) = (w.upgrade(), p.and_then(|p| p.get::<u8>())) {
                win.tag_selection(t);
            }
        });
        group.add_action(&tag);

        let open_with = gio::SimpleAction::new("open-with", Some(glib::VariantTy::STRING));
        let w = self.weak();
        open_with.connect_activate(move |_, p| {
            let (Some(win), Some(id)) = (w.upgrade(), p.and_then(|p| p.get::<String>())) else {
                return;
            };
            let files: Vec<gio::File> = win.selection().iter().map(|i| i.real_file()).collect();
            if let Some(app) = gio::AppInfo::all()
                .into_iter()
                .find(|a| a.id().as_deref() == Some(id.as_str()))
            {
                win.launch_with(&app, &files);
            }
        });
        group.add_action(&open_with);

        i.window.insert_action_group("win", Some(&group));
    }

    fn install_keys(&self) {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let w = self.weak();
        keys.connect_key_pressed(move |_, key, _, mods| match w.upgrade() {
            Some(win) => win.on_key(key, mods),
            None => glib::Propagation::Proceed,
        });
        self.0.window.add_controller(keys);
    }

    fn editing(&self) -> bool {
        gtk::prelude::GtkWindowExt::focus(&self.0.window).is_some_and(|f| {
            f.is::<gtk::Text>()
                || f.is::<gtk::TextView>()
                || f.ancestor(gtk::Entry::static_type()).is_some()
        })
    }

    fn on_key(&self, key: gdk::Key, mods: gdk::ModifierType) -> glib::Propagation {
        use glib::Propagation::{Proceed, Stop};
        let i = &self.0;
        let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
        let alt = mods.contains(gdk::ModifierType::ALT_MASK);
        let shift = mods.contains(gdk::ModifierType::SHIFT_MASK);
        let editing = self.editing();

        if !editing && !ctrl && !alt {
            let mut k = i.konami.borrow_mut();
            k.push(key.to_lower());
            if k.len() > KONAMI.len() {
                k.remove(0);
            }
            if k.as_slice() == KONAMI {
                k.clear();
                drop(k);
                for t in live_tiles() {
                    t.spin();
                }
            }
        }

        if self.quick_open() {
            match key {
                gdk::Key::space | gdk::Key::Escape => {
                    self.toggle_preview();
                    return Stop;
                }
                gdk::Key::Left | gdk::Key::Up => {
                    self.preview_step(-1);
                    return Stop;
                }
                gdk::Key::Right | gdk::Key::Down => {
                    self.preview_step(1);
                    return Stop;
                }
                _ => {}
            }
        }

        match key {
            gdk::Key::Escape if editing && i.search.has_focus() => {
                i.search.set_text("");
                self.focus_view();
                self.collapse_search();
                return Stop;
            }
            gdk::Key::f if ctrl => {
                self.expand_search();
                return Stop;
            }
            gdk::Key::l if ctrl => {
                i.path_bar.edit();
                return Stop;
            }
            gdk::Key::h if ctrl => {
                gio::prelude::ActionGroupExt::activate_action(&i.window, "win.toggle-hidden", None);
                return Stop;
            }
            gdk::Key::_1 if ctrl => self.set_view(View::Icons, true),
            gdk::Key::_2 if ctrl => self.set_view(View::List, true),
            gdk::Key::_3 if ctrl => self.set_view(View::Columns, true),
            gdk::Key::_4 if ctrl => self.toggle_preview(),
            gdk::Key::plus | gdk::Key::equal | gdk::Key::KP_Add if ctrl => self.step_zoom(1),
            gdk::Key::minus | gdk::Key::KP_Subtract if ctrl => self.step_zoom(-1),
            gdk::Key::_0 | gdk::Key::KP_0 if ctrl => self.set_zoom(1.0),
            gdk::Key::N | gdk::Key::n if ctrl && shift => self.new_folder(),
            gdk::Key::Left if alt => self.go_back(),
            gdk::Key::Right if alt => self.go_forward(),
            gdk::Key::Up if alt => self.go_up(),
            gdk::Key::F4 => {
                if let Some(l) = self.location() {
                    self.open_terminal(&l);
                }
            }
            _ if editing => return Proceed,
            gdk::Key::z if ctrl => self.undo(),
            gdk::Key::c if ctrl => self.copy_selection(false),
            gdk::Key::x if ctrl => self.copy_selection(true),
            gdk::Key::v if ctrl => self.paste(),
            gdk::Key::o if ctrl => self.open_selection(),
            gdk::Key::space if self.typeahead_active() => self.typeahead(' '),
            gdk::Key::space => self.toggle_preview(),
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::F2 if !ctrl && !alt => {
                self.rename_selection()
            }
            gdk::Key::Delete | gdk::Key::KP_Delete if shift => self.delete_selection(),
            gdk::Key::Delete | gdk::Key::KP_Delete => self.trash_selection(),
            gdk::Key::BackSpace => self.go_back(),
            gdk::Key::Escape => {
                i.sel.unselect_all();
            }
            _ => {
                if ctrl || alt {
                    return Proceed;
                }
                match key.to_unicode() {
                    Some(c) if !c.is_control() && i.view.get() != View::Columns => {
                        self.typeahead(c)
                    }
                    _ => return Proceed,
                }
            }
        }
        Stop
    }

    /// Avança `dir` níveis de zoom da grade (Ctrl+scroll, Ctrl+/-).
    fn step_zoom(&self, dir: i32) {
        let levels = file_tile::ZOOM_LEVELS;
        let cur = levels
            .iter()
            .position(|z| (z - file_tile::zoom()).abs() < 1e-3)
            .unwrap_or(1) as i32;
        let next = (cur + dir).clamp(0, levels.len() as i32 - 1) as usize;
        self.set_zoom(levels[next]);
    }

    fn set_zoom(&self, z: f32) {
        if self.0.view.get() != View::Icons {
            self.set_view(View::Icons, true);
        }
        if file_tile::set_zoom(z) {
            icon_view::fit_columns(&self.0.grid);
            let z = file_tile::zoom();
            config::update(|c| c.zoom = z);
            self.flash(&trf("Ícones em {}%", &[&(z * 100.0).round()]));
        }
    }

    fn expand_search(&self) {
        let i = &self.0;
        i.search_box.remove_css_class("collapsed");
        i.search_rev.set_visible(true);
        i.search_rev.set_reveal_child(true);
        i.search.grab_focus();
    }

    /// Recolhe a busca se estiver vazia.
    fn collapse_search(&self) {
        let i = &self.0;
        if !i.search.text().is_empty() {
            return;
        }
        i.search_rev.set_reveal_child(false);
        i.search_rev.set_visible(false);
        i.search_box.add_css_class("collapsed");
    }

    /// Digitando um nome agora há pouco (o espaço continua o nome).
    fn typeahead_active(&self) -> bool {
        let t = self.0.typeahead.borrow();
        !t.0.is_empty() && crate::anim::now_ms() - t.1 <= 1000
    }

    fn typeahead(&self, c: char) {
        let i = &self.0;
        let now = crate::anim::now_ms();
        let prefix = {
            let mut t = i.typeahead.borrow_mut();
            if now - t.1 > 1000 {
                t.0.clear();
            }
            t.0.extend(c.to_lowercase());
            t.1 = now;
            t.0.clone()
        };
        let n = i.sorted.n_items();
        let found = (0..n).find(|&p| {
            i.sorted
                .item(p)
                .and_downcast_ref::<FileItem>()
                .is_some_and(|it| it.with_name(|s| s.to_lowercase().starts_with(&prefix)))
        });
        if let Some(p) = found {
            self.select_position(p);
        }
    }

    fn select_position(&self, p: u32) {
        let i = &self.0;
        i.sel.select_item(p, true);
        match i.view.get() {
            View::Icons => i.grid.scroll_to(p, gtk::ListScrollFlags::FOCUS, None),
            View::List => i.list.scroll_to(
                p,
                None::<&gtk::ColumnViewColumn>,
                gtk::ListScrollFlags::FOCUS,
                None,
            ),
            View::Columns => {}
        }
    }

    fn focus_view(&self) {
        match self.0.view.get() {
            View::Icons => self.0.grid.grab_focus(),
            View::List => self.0.list.grab_focus(),
            View::Columns => {
                self.0.columns.focus_last();
                true
            }
        };
    }

    /// Troca a fonte (`None` = do sistema) e, se dada, a escala do texto.
    fn set_font(&self, family: Option<&str>, scale: Option<f32>) {
        let scale = scale.unwrap_or(config::get().text_scale);
        theme::set_font(family, scale);
        // O menu mostra a fonte atual como opção: remonta ao abrir.
        self.0.more.set_menu_model(None::<&gio::MenuModel>);
    }

    fn quick(&self) -> &QuickLook {
        self.0.quick.get_or_init(|| {
            let q = QuickLook::new();
            let root = &self.0.root;
            root.add_overlay(&q.root);
            // As partículas e voos continuam por cima da prévia.
            self.0.fx.widget().insert_after(root, Some(&q.root));
            q
        })
    }

    fn quick_open(&self) -> bool {
        self.0.quick.get().is_some_and(QuickLook::is_open)
    }

    fn redraw_all(&self) {
        for t in live_tiles() {
            t.queue_draw();
        }
        self.0.root.queue_draw();
        self.0.empty.canvas.queue_draw();
    }

    // ------------------------------------------------------------ navegação

    pub fn navigate(&self, file: &gio::File, push: bool) {
        if push {
            if let Some(cur) = self.location() {
                if !cur.equal(file) {
                    self.0.history.borrow_mut().push(cur);
                    self.0.future.borrow_mut().clear();
                }
            }
        }
        self.load(file, false);
    }

    fn go_back(&self) {
        let prev = self.0.history.borrow_mut().pop();
        if let Some(prev) = prev {
            if let Some(cur) = self.location() {
                self.0.future.borrow_mut().push(cur.clone());
                self.0.pending_select.replace(Some(cur));
            }
            self.load(&prev, true);
        }
    }

    fn go_forward(&self) {
        let next = self.0.future.borrow_mut().pop();
        if let Some(next) = next {
            if let Some(cur) = self.location() {
                self.0.history.borrow_mut().push(cur);
            }
            self.load(&next, false);
        }
    }

    fn go_up(&self) {
        let Some(cur) = self.location() else { return };
        if let Some(parent) = cur.parent() {
            self.0.pending_select.replace(Some(cur.clone()));
            self.navigate(&parent, true);
        }
    }

    fn load(&self, file: &gio::File, backwards: bool) {
        let i = &self.0;
        if backwards && i.view.get() != View::Columns {
            // O conteúdo antigo encolhe e some enquanto o novo entra.
            if let Some(view) = i.stack.visible_child() {
                if let Some(rect) = view.compute_bounds(&i.root) {
                    let paintable = gtk::WidgetPaintable::new(Some(&view)).current_image();
                    let focus = graphene::Point::new(
                        rect.x() + rect.width() / 2.0,
                        rect.y() + rect.height() * 0.3,
                    );
                    i.fx.ghost(paintable, rect, focus);
                }
            }
        }
        if self.quick_open() {
            self.quick().close(None);
        }
        i.location.replace(Some(file.clone()));
        let title = display_title(file);
        i.title.set_text(&title);
        i.window.set_title(Some(&format!("{title} — Burrow")));
        i.search
            .set_placeholder_text(Some(&trf("Buscar em {}", &[&title])));
        if !i.search.text().is_empty() {
            i.search.set_text("");
        }
        if !i.search.has_focus() {
            self.collapse_search();
        }
        if i.tag_filter.get() != 0 {
            i.tag_filter.set(0);
            i.sidebar.set_tag_filter(0);
            i.filter.changed(gtk::FilterChange::LessStrict);
        }
        i.col_sel.replace(None);
        i.empty.set(Empty::None);
        file_tile::arm_entrance();
        i.dir.load(file);
        i.sidebar.highlight(file);
        i.path_bar.set(file, &title, None);
        i.back_btn.set_sensitive(!i.history.borrow().is_empty());
        i.fwd_btn.set_sensitive(!i.future.borrow().is_empty());
        if i.view.get() == View::Columns {
            i.columns.show(file);
        }
        self.query_free_space(file);
    }

    fn query_free_space(&self, file: &gio::File) {
        let w = self.weak();
        let file = file.clone();
        glib::spawn_future_local(async move {
            let free = file
                .query_filesystem_info_future("filesystem::free", glib::Priority::LOW)
                .await
                .ok()
                .map(|i| fmt_size(i.attribute_uint64("filesystem::free")));
            if let Some(win) = w.upgrade() {
                win.0.free.replace(free.unwrap_or_default());
                win.refresh_status();
            }
        });
    }

    fn sidebar_pick(&self, place: &Place) {
        match place {
            Place::Location(f) => {
                self.0.columns.reset_root();
                self.navigate(f, true);
            }
            Place::Volume(v) => {
                let (w, v) = (self.weak(), v.clone());
                let parent = self.0.window.clone().upcast::<gtk::Window>();
                glib::spawn_future_local(async move {
                    match sidebar::mount_volume(&v, &parent).await {
                        Some(root) => {
                            if let Some(win) = w.upgrade() {
                                win.navigate(&root, true);
                            }
                        }
                        None => {
                            if let Some(win) = w.upgrade() {
                                win.flash(tr("Não foi possível montar o volume"));
                            }
                        }
                    }
                });
            }
            Place::Tag(t) => {
                let i = &self.0;
                let t = if i.tag_filter.get() == *t { 0 } else { *t };
                i.tag_filter.set(t);
                i.sidebar.set_tag_filter(t);
                if let Some(l) = self.location() {
                    i.sidebar.highlight(&l);
                }
                i.filter.changed(gtk::FilterChange::Different);
                self.refresh_empty();
            }
        }
    }

    fn on_dir_event(&self, ev: &DirEvent) {
        perf::dir_event(self, ev);
        let i = &self.0;
        match ev {
            DirEvent::Started => {}
            DirEvent::Finished | DirEvent::SearchFinished => {
                self.refresh_empty();
                let pending = i.pending_select.take();
                if let Some(p) = pending {
                    if let Some(pos) = self.position_of(&p) {
                        self.select_position(pos);
                    }
                }
                self.refresh_status();
            }
            DirEvent::Error(e) => {
                if e.matches(gio::IOErrorEnum::PermissionDenied) {
                    i.empty.set(Empty::NoAccess);
                } else {
                    self.flash(&trf("Erro ao abrir: {}", &[&e.message()]));
                }
            }
        }
    }

    fn position_of(&self, f: &gio::File) -> Option<u32> {
        let s = &self.0.sorted;
        (0..s.n_items()).find(|&p| {
            s.item(p)
                .and_downcast_ref::<FileItem>()
                .is_some_and(|it| it.file().equal(f) || it.real_file().equal(f))
        })
    }

    /// Seleciona `file` assim que ele aparecer no modelo, depois chama `then`.
    fn select_when_ready(&self, file: gio::File, tries: u32, then: impl FnOnce(&Win) + 'static) {
        if let Some(p) = self.position_of(&file) {
            self.select_position(p);
            let w = self.weak();
            // Deixa a célula ser criada antes de ancorar popovers nela.
            glib::idle_add_local_once(move || {
                if let Some(win) = w.upgrade() {
                    then(&win);
                }
            });
            return;
        }
        if tries == 0 {
            return;
        }
        let w = self.weak();
        glib::timeout_add_local_once(std::time::Duration::from_millis(40), move || {
            if let Some(win) = w.upgrade() {
                win.select_when_ready(file, tries - 1, then);
            }
        });
    }

    fn refresh_empty(&self) {
        let i = &self.0;
        if i.dir.is_loading() || i.empty.state() == Empty::NoAccess {
            return;
        }
        // Pasta vazia fica em branco, como no Finder; só a busca sem
        // resultados tem um aviso.
        let filtering =
            !i.query.borrow().is_empty() || i.tag_filter.get() != 0 || i.dir.is_search();
        let state = if i.view.get() != View::Columns && i.sorted.n_items() == 0 && filtering {
            Empty::NoResults
        } else {
            Empty::None
        };
        i.empty.set(state);
    }

    pub fn refresh_status(&self) {
        let i = &self.0;
        if crate::anim::now_ms() < i.flash_until.get() {
            return;
        }
        let (n, total) = if i.view.get() == View::Columns {
            (
                i.col_sel.borrow().is_some() as u64,
                i.columns.last_count() as u64,
            )
        } else {
            (i.sel.selection().size(), i.sorted.n_items() as u64)
        };
        let itens = tr(if total == 1 { "item" } else { "itens" });
        let mut s = match n {
            0 => trf("{} {}", &[&total, &itens]),
            1 => trf("{} de {} {} selecionado", &[&n, &total, &itens]),
            _ => trf("{} de {} {} selecionados", &[&n, &total, &itens]),
        };
        let free = i.free.borrow();
        if !free.is_empty() {
            s.push_str(&trf(" · {} disponíveis", &[&*free]));
        }
        i.status.set_text(&s);
    }

    /// Mensagem temporária na barra de status.
    fn flash(&self, msg: &str) {
        let i = &self.0;
        i.flash_until.set(crate::anim::now_ms() + 3000);
        i.status.set_text(msg);
        let w = self.weak();
        glib::timeout_add_local_once(std::time::Duration::from_millis(3050), move || {
            if let Some(win) = w.upgrade() {
                win.refresh_status();
            }
        });
    }

    fn refresh_path_selection(&self) {
        let i = &self.0;
        let Some(loc) = self.location() else { return };
        let sel = self.selection();
        let name = (sel.len() == 1).then(|| sel[0].name());
        i.path_bar.set(&loc, &display_title(&loc), name.as_deref());
    }

    pub fn column_file_selected(&self, item: Option<&FileItem>) {
        self.0.col_sel.replace(item.cloned());
        self.refresh_status();
        self.refresh_path_selection();
    }

    // ------------------------------------------------------- visualizações

    fn set_view(&self, v: View, animate: bool) {
        let i = &self.0;
        for (bv, b) in &i.view_btns {
            if *bv == v && !b.is_active() {
                b.set_active(true);
            }
        }
        if animate && i.view.get() == v {
            return;
        }
        // FLIP: guarda onde cada ícone visível estava.
        let old = if animate {
            self.flip_capture()
        } else {
            Vec::new()
        };
        // O item selecionado continua selecionado nas colunas.
        let carry = (v == View::Columns && i.view.get() != View::Columns)
            .then(|| self.selection())
            .and_then(|s| (s.len() == 1).then(|| s[0].file().clone()));
        i.view.set(v);
        // Só a visualização visível fica ligada ao modelo; as outras não
        // recebem mudanças nem mantêm widgets vinculados.
        match v {
            View::Icons => {
                i.grid.set_model(Some(&i.sel));
                i.list.set_model(None::<&gtk::MultiSelection>);
            }
            View::List => {
                i.list.set_model(Some(&i.sel));
                i.grid.set_model(None::<&gtk::MultiSelection>);
            }
            View::Columns => {
                i.grid.set_model(None::<&gtk::MultiSelection>);
                i.list.set_model(None::<&gtk::MultiSelection>);
            }
        }
        i.stack.set_visible_child_name(v.name());
        config::update(|c| c.view = v.name().into());
        if v == View::Columns {
            if let Some(l) = self.location() {
                i.columns.reset_root();
                i.columns.show(&l);
            }
            if let Some(f) = carry {
                self.reveal_in_columns(f, 25);
            }
        }
        // A visualização antiga sumiu com o foco; sem isso ele cai numa linha
        // da barra lateral, que a ListBox então seleciona.
        if !i.search.has_focus() {
            self.focus_view();
        }
        self.refresh_empty();
        self.refresh_status();
        if v != View::Columns {
            self.flip_play(old);
        }
    }

    /// FLIP, passo 1: onde cada ícone visível (ícones/lista) está agora,
    /// contando o deslocamento de uma animação em curso.
    fn flip_capture(&self) -> Vec<(FileItem, graphene::Rect)> {
        let mode = match self.0.view.get() {
            View::Icons => Mode::Grid,
            View::List => Mode::Row,
            View::Columns => return Vec::new(),
        };
        if !crate::anim::enabled() {
            return Vec::new();
        }
        // Só a visualização atual: a escondida pode manter ícones vinculados.
        live_tiles()
            .into_iter()
            .filter(|t| t.mode() == mode)
            .filter_map(|t| {
                let r = self.icon_rect_of(&t)?;
                let (ox, oy) = t.visual_offset();
                Some((t.item()?, r.offset_r(ox, oy)))
            })
            .collect()
    }

    /// FLIP, passo 2: depois do próximo layout, cada ícone sai de onde
    /// estava e desliza até o lugar novo.
    fn flip_play(&self, old: Vec<(FileItem, graphene::Rect)>) {
        let i = &self.0;
        let mode = match i.view.get() {
            View::Icons => Mode::Grid,
            View::List => Mode::Row,
            View::Columns => return,
        };
        let Some(clock) = i.window.frame_clock().filter(|_| !old.is_empty()) else {
            i.flip_pending.set(false);
            return;
        };
        let handler: Rc<RefCell<Option<glib::SignalHandlerId>>> = Rc::default();
        let h2 = handler.clone();
        let w = self.weak();
        let id = clock.connect_layout(move |clock| {
            if let Some(id) = h2.take() {
                clock.disconnect(id);
            }
            let Some(win) = w.upgrade() else { return };
            win.0.flip_pending.set(false);
            for t in live_tiles().into_iter().filter(|t| t.mode() == mode) {
                let Some(item) = t.item() else { continue };
                let Some((_, from)) = old.iter().find(|(i, _)| i == &item) else {
                    continue;
                };
                let Some(to) = win.icon_rect_of(&t) else {
                    continue;
                };
                let dx = (from.x() + from.width() / 2.0) - (to.x() + to.width() / 2.0);
                let dy = (from.y() + from.height() / 2.0) - (to.y() + to.height() / 2.0);
                let sc = (from.width() / to.width().max(1.0)).clamp(0.3, 3.0);
                if dx.abs() > 0.5 || dy.abs() > 0.5 || (sc - 1.0).abs() > 0.01 {
                    t.fly_from(dx, dy, sc);
                }
            }
        });
        handler.replace(Some(id));
    }

    /// Antes de a lista mudar (itens entrando/saindo): os vizinhos
    /// deslizam para o lugar novo em vez de pular. Só na grade: na lista
    /// só o nome é um ícone animável, e as outras colunas pulariam.
    fn before_change(&self, removed: u32, added: u32) {
        let i = &self.0;
        if i.flip_pending.get()
            || i.dir.is_loading()
            || i.view.get() != View::Icons
            || removed + added > 64
        {
            return;
        }
        let old = self.flip_capture();
        if old.is_empty() {
            return;
        }
        i.flip_pending.set(true);
        self.flip_play(old);
    }

    fn icon_rect_of(&self, t: &FileTile) -> Option<graphene::Rect> {
        let r = t.icon_rect();
        let p = t.compute_point(&self.0.root, &graphene::Point::new(r.x(), r.y()))?;
        Some(graphene::Rect::new(p.x(), p.y(), r.width(), r.height()))
    }

    fn toggle_hidden(&self) {
        let i = &self.0;
        let on = !i.show_hidden.get();
        i.show_hidden.set(on);
        let old = if i.view.get() == View::Icons {
            self.flip_capture()
        } else {
            Vec::new()
        };
        i.filter.changed(if on {
            gtk::FilterChange::LessStrict
        } else {
            gtk::FilterChange::MoreStrict
        });
        i.columns.set_show_hidden(on);
        if !i.flip_pending.replace(true) {
            self.flip_play(old);
        }
        config::update(|c| c.show_hidden = on);
        self.flash(tr(if on {
            "Mostrando arquivos ocultos"
        } else {
            "Ocultando arquivos ocultos"
        }));
    }

    // ------------------------------------------------------------ seleção

    pub fn selection(&self) -> Vec<FileItem> {
        let i = &self.0;
        if i.view.get() == View::Columns {
            return i.columns.selection();
        }
        let bs = i.sel.selection();
        (0..bs.size().min(100_000))
            .filter_map(|k| i.sorted.item(bs.nth(k as u32)).and_downcast::<FileItem>())
            .collect()
    }

    pub fn drag_files_for(&self, item: &FileItem) -> Vec<gio::File> {
        let sel = self.selection();
        if sel.contains(item) {
            sel.iter().map(|i| i.real_file()).collect()
        } else {
            vec![item.real_file()]
        }
    }

    pub fn activate_position(&self, pos: u32) {
        if let Some(item) = self.0.sorted.item(pos).and_downcast::<FileItem>() {
            self.open_item(&item);
        }
    }

    fn open_selection(&self) {
        let sel = self.selection();
        if sel.len() == 1 {
            self.open_item(&sel[0]);
        } else {
            let files: Vec<gio::File> = sel
                .iter()
                .filter(|i| !i.is_dir())
                .map(|i| i.real_file())
                .collect();
            for f in files {
                self.launch(&f);
            }
        }
    }

    pub fn open_item(&self, item: &FileItem) {
        if item.is_dir() {
            self.navigate(&item.real_file(), true);
            return;
        }
        let file = item.real_file();
        if item
            .file()
            .uri_scheme()
            .as_deref()
            .is_some_and(|s| s != "file")
        {
            // Atalhos (recent://, network://): descobre se o destino é pasta.
            let w = self.weak();
            glib::spawn_future_local(async move {
                let is_dir = file
                    .query_info_future(
                        "standard::type",
                        gio::FileQueryInfoFlags::NONE,
                        glib::Priority::HIGH,
                    )
                    .await
                    .is_ok_and(|i| i.file_type() == gio::FileType::Directory);
                if let Some(win) = w.upgrade() {
                    if is_dir {
                        win.navigate(&file, true);
                    } else {
                        win.launch(&file);
                    }
                }
            });
            return;
        }
        self.launch(&file);
    }

    fn launch(&self, file: &gio::File) {
        let w = self.weak();
        gtk::FileLauncher::new(Some(file)).launch(
            Some(&self.0.window),
            gio::Cancellable::NONE,
            move |r| {
                if let (Err(e), Some(win)) = (r, w.upgrade()) {
                    if !e.matches(gtk::DialogError::Dismissed) {
                        win.flash(&trf("Não foi possível abrir: {}", &[&e.message()]));
                    }
                }
            },
        );
    }

    fn launch_with(&self, app: &gio::AppInfo, files: &[gio::File]) {
        let ctx = WidgetExt::display(&self.0.window).app_launch_context();
        if let Err(e) = app.launch(files, Some(&ctx)) {
            self.flash(&trf("Não foi possível abrir: {}", &[&e.message()]));
        }
    }

    pub fn open_with_popover(&self, item: &FileItem) -> gtk::Popover {
        let pop = gtk::Popover::new();
        pop.add_css_class("menu-pop");
        let b = gtk::Box::new(gtk::Orientation::Vertical, 2);
        let apps = gio::AppInfo::all_for_type(&item.content_type());
        if apps.is_empty() {
            b.append(&gtk::Label::new(Some(tr("Nenhum aplicativo encontrado"))));
        }
        for app in apps {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            if let Some(icon) = app.icon() {
                let img = gtk::Image::from_gicon(&icon);
                img.set_pixel_size(16);
                row.append(&img);
            }
            row.append(&gtk::Label::new(Some(&app.name())));
            let btn = gtk::Button::builder().child(&row).build();
            btn.add_css_class("flat-row");
            let (w, file, p) = (self.weak(), item.real_file(), pop.downgrade());
            btn.connect_clicked(move |_| {
                if let Some(win) = w.upgrade() {
                    win.launch_with(&app, std::slice::from_ref(&file));
                }
                if let Some(p) = p.upgrade() {
                    p.popdown();
                }
            });
            b.append(&btn);
        }
        pop.set_child(Some(&b));
        pop
    }

    pub fn open_terminal(&self, dir: &gio::File) {
        let Some(path) = dir.path() else {
            self.flash(tr("O terminal só abre em pastas locais"));
            return;
        };
        let env_term = std::env::var("TERMINAL").ok();
        let candidates = ["x-terminal-emulator", "gnome-terminal"]
            .into_iter()
            .map(String::from)
            .chain(env_term);
        for prog in candidates {
            if glib::find_program_in_path(&prog).is_some()
                && std::process::Command::new(&prog)
                    .current_dir(&path)
                    .spawn()
                    .is_ok()
            {
                return;
            }
        }
        self.flash(tr(
            "Nenhum terminal encontrado (x-terminal-emulator, gnome-terminal ou $TERMINAL)",
        ));
    }

    // ------------------------------------------------------------- menus

    pub fn context_menu(&self, tile: &FileTile, pos: u32, x: f64, y: f64) {
        let i = &self.0;
        if tile.mode() != Mode::Column && !i.sel.is_selected(pos) {
            i.sel.select_item(pos, true);
        }
        let Some(item) = tile.item() else { return };
        let menu = gio::Menu::new();
        let s1 = gio::Menu::new();
        s1.append(Some(tr("Abrir")), Some("win.open"));
        if !item.is_dir() {
            let apps = gio::Menu::new();
            for app in gio::AppInfo::all_for_type(&item.content_type())
                .into_iter()
                .take(12)
            {
                if let Some(id) = app.id() {
                    apps.append(
                        Some(&app.name()),
                        Some(&gio::Action::print_detailed_name(
                            "win.open-with",
                            Some(&id.to_variant()),
                        )),
                    );
                }
            }
            s1.append_submenu(Some(tr("Abrir com")), &apps);
        }
        s1.append(Some(tr("Prévia rápida")), Some("win.preview"));
        menu.append_section(None, &s1);
        let s2 = gio::Menu::new();
        s2.append(Some(tr("Renomear…")), Some("win.rename"));
        s2.append(Some(tr("Copiar")), Some("win.copy"));
        s2.append(Some(tr("Recortar")), Some("win.cut"));
        if item.is_dir() {
            s2.append(Some(tr("Colar")), Some("win.paste"));
        }
        menu.append_section(None, &s2);
        let tags = gio::Menu::new();
        tags.append(Some(tr("Nenhuma")), Some("win.tag(byte 0)"));
        for (k, (name, _)) in theme::TAGS.iter().enumerate() {
            tags.append(Some(tr(name)), Some(&format!("win.tag(byte {})", k + 1)));
        }
        let s3 = gio::Menu::new();
        s3.append_submenu(Some(tr("Etiqueta")), &tags);
        menu.append_section(None, &s3);
        let s4 = gio::Menu::new();
        s4.append(Some(tr("Mover para a lixeira")), Some("win.trash"));
        s4.append(Some(tr("Apagar permanentemente…")), Some("win.delete"));
        menu.append_section(None, &s4);
        if item.is_dir() {
            let s5 = gio::Menu::new();
            s5.append(Some(tr("Abrir terminal aqui")), Some("win.terminal-at"));
            menu.append_section(None, &s5);
        }
        self.popup_menu(&menu, tile.upcast_ref(), x, y);
    }

    pub fn background_menu(&self, anchor: &gtk::Widget, x: f64, y: f64) {
        self.0.sel.unselect_all();
        self.popup_menu(&more_menu(true), anchor, x, y);
    }

    // ---------------------------------------------------------- operações

    /// Mostra `pop` apontando para `rect` (em coordenadas de `anchor`), mas
    /// pendurado na raiz da janela: dentro de uma GridView/ColumnView o
    /// popover herdaria estilos das views e morreria com o tile reciclado.
    fn show_popover(
        &self,
        pop: &impl IsA<gtk::Popover>,
        anchor: &gtk::Widget,
        rect: graphene::Rect,
    ) {
        let root = &self.0.root;
        let origin = anchor
            .compute_point(root, &graphene::Point::new(rect.x(), rect.y()))
            .unwrap_or_else(|| graphene::Point::new(rect.x(), rect.y()));
        let pop = pop.as_ref();
        pop.set_parent(root);
        pop.set_pointing_to(Some(&gdk::Rectangle::new(
            origin.x() as i32,
            origin.y() as i32,
            rect.width().max(1.0) as i32,
            rect.height().max(1.0) as i32,
        )));
        pop.connect_closed(|p| {
            let p = p.clone();
            glib::idle_add_local_once(move || p.unparent());
        });
        pop.popup();
    }

    fn popup_menu(&self, menu: &gio::Menu, anchor: &gtk::Widget, x: f64, y: f64) {
        let pop = gtk::PopoverMenu::from_model(Some(menu));
        pop.set_has_arrow(false);
        pop.set_halign(gtk::Align::Start);
        self.show_popover(
            &pop,
            anchor,
            graphene::Rect::new(x as f32, y as f32, 1.0, 1.0),
        );
    }

    fn progress_cb(&self) -> file_ops::Progress {
        let p = self.0.progress.clone();
        Rc::new(move |f| p.set(f))
    }

    /// Ponto central (em coordenadas da janela) de onde um item está.
    fn tile_center(&self, item: &FileItem) -> Option<(FileTile, graphene::Rect)> {
        let t = tile_for(item)?;
        let r = self.icon_rect_of(&t)?;
        Some((t, r))
    }

    pub fn drop_files(&self, files: Vec<gio::File>, dest: &gio::File, mods: gdk::ModifierType) {
        let mode = if mods.contains(gdk::ModifierType::CONTROL_MASK) {
            Transfer::Copy
        } else if mods.contains(gdk::ModifierType::SHIFT_MASK) {
            Transfer::Move
        } else {
            Transfer::Auto
        };
        // Descarta o que não faz nada: soltar uma pasta nela mesma (ou num
        // descendente) e mover para a pasta onde o arquivo já está.
        let files: Vec<gio::File> = files
            .into_iter()
            .filter(|f| !f.equal(dest) && !dest.has_prefix(f))
            .filter(|f| mode == Transfer::Copy || !f.parent().is_some_and(|p| p.equal(dest)))
            .collect();
        if files.is_empty() {
            return;
        }
        self.transfer(files, dest.clone(), mode);
    }

    fn transfer(&self, files: Vec<gio::File>, dest: gio::File, mode: Transfer) {
        let i = &self.0;
        // Fantasmas translúcidos voam até o destino.
        let dest_tile = live_tiles()
            .into_iter()
            .find(|t| t.item().is_some_and(|it| it.real_file().equal(&dest)));
        let to = dest_tile
            .as_ref()
            .and_then(|t| self.icon_rect_of(t))
            .map(|r| graphene::Point::new(r.x() + r.width() / 2.0, r.y() + r.height() / 2.0))
            .or_else(|| i.sidebar.point_for(&dest, &i.root));
        if let Some(to) = to {
            for f in files.iter().take(6) {
                let Some(t) = live_tiles()
                    .into_iter()
                    .find(|t| t.item().is_some_and(|it| it.real_file().equal(f)))
                else {
                    continue;
                };
                let (Some(node), Some(r)) = (t.icon_node(), self.icon_rect_of(&t)) else {
                    continue;
                };
                i.fx.fly(
                    FlightSpec {
                        node,
                        size: (r.width(), r.height()),
                        from: graphene::Point::new(
                            r.x() + r.width() / 2.0,
                            r.y() + r.height() / 2.0,
                        ),
                        to,
                        arc: 60.0,
                        scale_to: 0.35,
                        spin: 0.0,
                        ms: 420.0,
                        opacity: (0.6, 0.15),
                    },
                    || {},
                );
            }
        }
        let w = self.weak();
        let progress = self.progress_cb();
        let here = self.location();
        glib::spawn_future_local(async move {
            let res = file_ops::transfer(&files, &dest, mode, progress).await;
            let Some(win) = w.upgrade() else { return };
            match res {
                Ok(created) if created.is_empty() => {}
                Ok(created) => {
                    if here.as_ref().is_some_and(|h| h.equal(&dest)) {
                        for c in &created {
                            win.0.dir.insert_now(c, 2);
                        }
                    }
                    let tile = live_tiles()
                        .into_iter()
                        .find(|t| t.item().is_some_and(|it| it.real_file().equal(&dest)));
                    let k = created.len();
                    match tile {
                        Some(t) => t.bounce_badge(&format!("+{k}")),
                        None => {
                            win.0.sidebar.bounce(&dest, k);
                        }
                    }
                }
                Err(e) => win.flash(&trf("Falha ao transferir: {}", &[&e.message()])),
            }
        });
    }

    fn copy_selection(&self, cut: bool) {
        let files: Vec<gio::File> = self.selection().iter().map(|i| i.real_file()).collect();
        if files.is_empty() {
            return;
        }
        let provider =
            gdk::ContentProvider::for_value(&gdk::FileList::from_array(&files).to_value());
        if self
            .0
            .window
            .clipboard()
            .set_content(Some(&provider))
            .is_err()
        {
            return;
        }
        let n = files.len();
        self.0.cut.replace(cut.then_some(files));
        self.flash(&trf(
            if cut {
                "{} recortado(s) para a área de transferência"
            } else {
                "{} copiado(s) para a área de transferência"
            },
            &[&n],
        ));
    }

    fn paste(&self) {
        let Some(dest) = self.location() else { return };
        if matches!(
            dest.uri_scheme().as_deref(),
            Some("trash" | "recent" | "network")
        ) {
            return;
        }
        let dest = self
            .selection()
            .first()
            .filter(|i| i.is_dir() && self.selection().len() == 1)
            .map(|i| i.real_file())
            .unwrap_or(dest);
        let clip = self.0.window.clipboard();
        let w = self.weak();
        glib::spawn_future_local(async move {
            let Ok(v) = clip
                .read_value_future(gdk::FileList::static_type(), glib::Priority::DEFAULT)
                .await
            else {
                return;
            };
            let Ok(list) = v.get::<gdk::FileList>() else {
                return;
            };
            let files = list.files();
            let Some(win) = w.upgrade() else { return };
            let cut = win.0.cut.borrow().as_ref().is_some_and(|c| {
                c.len() == files.len() && c.iter().zip(&files).all(|(a, b)| a.equal(b))
            });
            if cut {
                win.0.cut.replace(None);
            }
            win.transfer(
                files,
                dest,
                if cut { Transfer::Move } else { Transfer::Copy },
            );
        });
    }

    fn trash_selection(&self) {
        let items = self.selection();
        if items.is_empty() {
            return;
        }
        if self.location().and_then(|l| l.uri_scheme()).as_deref() == Some("trash") {
            self.delete_selection();
            return;
        }
        let files = items.iter().map(|i| i.file().clone()).collect();
        self.trash_files(files, items);
    }

    /// Lixeira comilona: ícones voam em arco até a Lixeira, que mastiga.
    fn trash_files(&self, files: Vec<gio::File>, items: Vec<FileItem>) {
        let i = &self.0;
        let n = files.len();
        let target = i.sidebar.trash_point(&i.root);
        let mut flying = 0;
        if let Some(to) = target {
            for item in items.iter().take(8) {
                let Some((t, r)) = self.tile_center(item) else {
                    continue;
                };
                let Some(node) = t.icon_node() else { continue };
                flying += 1;
                let sb = i.sidebar.clone();
                let last = flying == 1;
                i.fx.fly(
                    FlightSpec {
                        node,
                        size: (r.width(), r.height()),
                        from: graphene::Point::new(
                            r.x() + r.width() / 2.0,
                            r.y() + r.height() / 2.0,
                        ),
                        to,
                        arc: 90.0,
                        scale_to: 0.18,
                        spin: -220.0,
                        ms: 520.0 + flying as f32 * 30.0,
                        opacity: (1.0, 0.7),
                    },
                    move || {
                        if last {
                            sb.chomp(n);
                        }
                    },
                );
            }
        }
        // Some da lista já: o ícone voando assume o lugar dele.
        let removed: Vec<FileItem> = files.iter().filter_map(|f| i.dir.remove_now(f)).collect();
        let w = self.weak();
        glib::spawn_future_local(async move {
            let res = file_ops::trash(&files).await;
            let Some(win) = w.upgrade() else { return };
            match res {
                Ok(_) => {
                    if flying == 0 {
                        win.0.sidebar.chomp(n);
                    }
                }
                Err(e) => {
                    win.flash(&trf(
                        "Não foi possível mover para a lixeira: {}",
                        &[&e.message()],
                    ));
                    win.restore_items(removed, true).await;
                }
            }
        });
    }

    /// Devolve à lista os itens tirados antes de uma operação que falhou
    /// (só os que ainda existem) e, se `shake`, eles tremem.
    async fn restore_items(&self, items: Vec<FileItem>, shake: bool) {
        let mut back = Vec::new();
        for it in items {
            let alive = it
                .file()
                .query_info_future(
                    "standard::type",
                    gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS,
                    glib::Priority::DEFAULT,
                )
                .await
                .is_ok();
            if alive {
                self.0.dir.restore(&it);
                back.push(it);
            }
        }
        if !shake || back.is_empty() {
            return;
        }
        // Depois do layout, para os ícones já existirem.
        glib::timeout_add_local_once(std::time::Duration::from_millis(60), move || {
            for it in &back {
                if let Some(t) = tile_for(it) {
                    t.shake();
                }
            }
        });
    }

    /// Apagar de vez: confirma e o ícone vira papel picado.
    fn delete_selection(&self) {
        let items = self.selection();
        if items.is_empty() {
            return;
        }
        let n = items.len();
        let dialog = gtk::AlertDialog::builder()
            .modal(true)
            .message(if n == 1 {
                trf("Apagar “{}” permanentemente?", &[&items[0].name()])
            } else {
                trf("Apagar {} itens permanentemente?", &[&n])
            })
            .detail(tr("Esta ação não pode ser desfeita."))
            .buttons([tr("Cancelar"), tr("Apagar")])
            .cancel_button(0)
            .default_button(0)
            .build();
        let w = self.weak();
        let parent = self.0.window.clone();
        glib::spawn_future_local(async move {
            if dialog.choose_future(Some(&parent)).await != Ok(1) {
                return;
            }
            let Some(win) = w.upgrade() else { return };
            for it in &items {
                if let Some((_, r)) = win.tile_center(it) {
                    let color = if it.is_dir() {
                        theme::palette().folder_front
                    } else {
                        theme::rgba(icons::badge_for(&it.name()).color)
                    };
                    win.0.fx.shred(r, color);
                }
            }
            let files: Vec<gio::File> = items.iter().map(|i| i.file().clone()).collect();
            let removed: Vec<FileItem> = files
                .iter()
                .filter_map(|f| win.0.dir.remove_now(f))
                .collect();
            if let Err(e) = file_ops::delete(&files).await {
                win.flash(&trf("Erro ao apagar: {}", &[&e.message()]));
                win.restore_items(removed, true).await;
            }
        });
    }

    fn undo(&self) {
        let w = self.weak();
        let progress = self.progress_cb();
        glib::spawn_future_local(async move {
            let res = file_ops::undo(progress).await;
            let Some(win) = w.upgrade() else { return };
            match res {
                Ok(None) => win.flash(tr("Nada para desfazer")),
                Ok(Some(Undone::Other(msg))) => win.flash(tr(msg)),
                Ok(Some(Undone::Restored(files))) if files.is_empty() => {
                    win.flash(tr("Nada para desfazer"))
                }
                Ok(Some(Undone::Restored(files))) => {
                    let here = win.location();
                    for f in &files {
                        if here
                            .as_ref()
                            .is_some_and(|h| f.parent().is_some_and(|p| p.equal(h)))
                        {
                            win.0.dir.expect(f, 2);
                            win.0.dir.insert_now(f, 2);
                        }
                    }
                    win.flash(&trf("{} item(ns) de volta da lixeira", &[&files.len()]));
                    // O arquivo volta voando da Lixeira para o lugar.
                    let w2 = win.weak();
                    glib::timeout_add_local_once(
                        std::time::Duration::from_millis(120),
                        move || {
                            let Some(win) = w2.upgrade() else { return };
                            let i = &win.0;
                            let Some(from) = i.sidebar.trash_point(&i.root) else {
                                return;
                            };
                            for f in files.iter().take(8) {
                                let Some(t) = live_tiles()
                                    .into_iter()
                                    .find(|t| t.item().is_some_and(|it| it.file().equal(f)))
                                else {
                                    continue;
                                };
                                let (Some(node), Some(r)) = (t.icon_node(), win.icon_rect_of(&t))
                                else {
                                    continue;
                                };
                                t.play_entrance(380);
                                i.fx.fly(
                                    FlightSpec {
                                        node,
                                        size: (r.width(), r.height()),
                                        from,
                                        to: graphene::Point::new(
                                            r.x() + r.width() / 2.0,
                                            r.y() + r.height() / 2.0,
                                        ),
                                        arc: 90.0,
                                        scale_to: 1.0,
                                        spin: 220.0,
                                        ms: 460.0,
                                        opacity: (0.7, 1.0),
                                    },
                                    || {},
                                );
                            }
                        },
                    );
                }
                Err(e) => win.flash(&trf("Não foi possível desfazer: {}", &[&e.message()])),
            }
        });
    }

    fn new_folder(&self) {
        let Some(dir) = self.location() else { return };
        if dir.path().is_none() {
            return;
        }
        let w = self.weak();
        glib::spawn_future_local(async move {
            let res = file_ops::new_folder(&dir).await;
            let Some(win) = w.upgrade() else { return };
            match res {
                Ok(f) => {
                    win.0.dir.expect(&f, 1);
                    win.0.dir.insert_now(&f, 1);
                    win.select_when_ready(f, 25, |win| win.rename_selection());
                }
                Err(e) => win.flash(&trf("Não foi possível criar a pasta: {}", &[&e.message()])),
            }
        });
    }

    fn rename_selection(&self) {
        let sel = self.selection();
        let [item] = sel.as_slice() else { return };
        let item = item.clone();
        let (anchor, rect): (gtk::Widget, graphene::Rect) = match tile_for(&item) {
            Some(t) => {
                let r = t.label_rect();
                (t.upcast(), r)
            }
            None => {
                let l = self.0.title.clone();
                let r = graphene::Rect::new(0.0, 0.0, l.width() as f32, l.height() as f32);
                (l.upcast(), r)
            }
        };
        let entry = gtk::Entry::builder()
            .text(item.name())
            .width_chars(24)
            .build();
        let pop = gtk::Popover::builder()
            .child(&entry)
            .position(gtk::PositionType::Bottom)
            .build();
        pop.add_css_class("rename-pop");
        self.show_popover(&pop, &anchor, rect);
        entry.grab_focus();
        let name = item.name();
        let stem = if item.is_dir() {
            name.chars().count()
        } else {
            name.rfind('.')
                .filter(|&i| i > 0)
                .map(|i| name[..i].chars().count())
                .unwrap_or(name.chars().count())
        };
        entry.select_region(0, stem as i32);
        entry.connect_changed(|e| e.remove_css_class("error"));
        let (w, p) = (self.weak(), pop.downgrade());
        entry.connect_activate(move |e| {
            let new = e.text().trim().to_string();
            let (Some(win), Some(pop)) = (w.upgrade(), p.upgrade()) else {
                return;
            };
            if new.is_empty() || new.contains('/') || new == "." || new == ".." {
                e.add_css_class("error");
                return;
            }
            pop.popdown();
            if new == item.name() {
                return;
            }
            let (w, file) = (win.weak(), item.file().clone());
            win.0.dir.expect(
                &file
                    .parent()
                    .map(|p| p.child(&new))
                    .unwrap_or_else(|| file.clone()),
                3,
            );
            glib::spawn_future_local(async move {
                let res = file_ops::rename(&file, &new).await;
                let Some(win) = w.upgrade() else { return };
                match res {
                    Ok(to) => {
                        win.0.dir.expect(&to, 3);
                        win.select_when_ready(to, 25, |_| {});
                    }
                    Err(e) => {
                        win.flash(&trf("Não foi possível renomear: {}", &[&e.message()]));
                        if let Some(t) = win.0.dir.find(&file).and_then(|i| tile_for(&i)) {
                            t.shake();
                        }
                    }
                }
            });
        });
    }

    fn tag_selection(&self, tag: u8) {
        let items = self.selection();
        for item in items {
            let w = self.weak();
            glib::spawn_future_local(async move {
                let res = tags::set_tag(&item, tag).await;
                let Some(win) = w.upgrade() else { return };
                match res {
                    Ok(()) => {
                        if let (Some(color), Some((_, r))) =
                            (theme::tag_color(tag), win.tile_center(&item))
                        {
                            win.0.fx.confetti(
                                r.x() + r.width() / 2.0,
                                r.y() + r.height() / 2.0,
                                color,
                                28,
                            );
                        }
                        if win.0.tag_filter.get() != 0 {
                            win.0.filter.changed(gtk::FilterChange::Different);
                        }
                    }
                    Err(e) => win.flash(&trf("Não foi possível etiquetar: {}", &[&e.message()])),
                }
            });
        }
    }

    // ----------------------------------------------------------- prévia

    fn toggle_preview(&self) {
        if self.quick_open() {
            let to = self
                .quick()
                .item()
                .and_then(|it| self.tile_center(&it))
                .map(|(_, r)| r);
            self.quick().close(to);
            // O foco pode ter ficado no texto da prévia.
            self.focus_view();
            return;
        }
        let sel = self.selection();
        let Some(item) = sel.first().cloned() else {
            return;
        };
        let from = self.tile_center(&item).map(|(_, r)| r);
        self.quick().open(&item, from);
    }

    fn preview_step(&self, d: i32) {
        let i = &self.0;
        let Some(cur) = self.quick_open().then(|| self.quick().item()).flatten() else {
            return;
        };
        let Some(pos) = self.position_of(cur.file()) else {
            return;
        };
        let n = i.sorted.n_items() as i32;
        let np = (pos as i32 + d).clamp(0, n - 1) as u32;
        if np == pos {
            return;
        }
        self.select_position(np);
        if let Some(item) = i.sorted.item(np).and_downcast::<FileItem>() {
            self.quick().set_item(&item);
        }
    }
}

fn more_menu(with_paste: bool) -> gio::Menu {
    let menu = gio::Menu::new();
    let s1 = gio::Menu::new();
    s1.append(Some(tr("Nova pasta")), Some("win.new-folder"));
    if with_paste {
        s1.append(Some(tr("Colar")), Some("win.paste"));
    }
    s1.append(Some(tr("Abrir terminal aqui")), Some("win.terminal"));
    menu.append_section(None, &s1);
    let s2 = gio::Menu::new();
    s2.append(
        Some(tr("Mostrar arquivos ocultos")),
        Some("win.toggle-hidden"),
    );
    s2.append(Some(tr("Desfazer")), Some("win.undo"));
    let accents = gio::Menu::new();
    for (name, hex) in ACCENTS {
        accents.append(Some(tr(name)), Some(&format!("win.accent('{hex}')")));
    }
    s2.append_submenu(Some(tr("Cor de destaque")), &accents);
    let themes = gio::Menu::new();
    let builtin = gio::Menu::new();
    let user = gio::Menu::new();
    for t in theme::themes() {
        let target = if t.user { &user } else { &builtin };
        target.append(
            Some(tr(&t.name)),
            Some(&gio::Action::print_detailed_name(
                "win.theme",
                Some(&t.id.to_variant()),
            )),
        );
    }
    themes.append_section(None, &builtin);
    if user.n_items() > 0 {
        themes.append_section(Some(tr("Meus temas")), &user);
    }
    let manage = gio::Menu::new();
    manage.append(Some(tr("Pasta de temas…")), Some("win.open-themes"));
    themes.append_section(None, &manage);
    s2.append_submenu(Some(tr("Tema")), &themes);
    s2.append_submenu(Some(tr("Fonte")), &font_menu());
    s2.append_submenu(Some(tr("Idioma")), &lang_menu());
    menu.append_section(None, &s2);
    menu
}

fn scale_id(k: f32) -> String {
    format!("{k:.2}")
}

fn lang_menu() -> gio::Menu {
    let menu = gio::Menu::new();
    let item = |label: &str, id: &str| {
        gio::MenuItem::new(
            Some(label),
            Some(&gio::Action::print_detailed_name(
                "win.lang",
                Some(&id.to_variant()),
            )),
        )
    };
    menu.append_item(&item(tr("Idioma do sistema"), "auto"));
    for (id, name) in crate::i18n::LANGS {
        menu.append_item(&item(name, id));
    }
    menu
}

fn font_menu() -> gio::Menu {
    let cfg = config::get();
    let menu = gio::Menu::new();
    let fam = gio::Menu::new();
    let item = |label: &str, family: &str| {
        gio::MenuItem::new(
            Some(label),
            Some(&gio::Action::print_detailed_name(
                "win.font",
                Some(&family.to_variant()),
            )),
        )
    };
    fam.append_item(&item(tr("Fonte do sistema"), ""));
    if !cfg.font.is_empty() {
        fam.append_item(&item(&cfg.font, &cfg.font));
    }
    fam.append(Some(tr("Escolher fonte…")), Some("win.choose-font"));
    menu.append_section(None, &fam);
    let sizes = gio::Menu::new();
    for (name, k) in config::TEXT_SCALES {
        sizes.append(
            Some(tr(name)),
            Some(&gio::Action::print_detailed_name(
                "win.text-scale",
                Some(&scale_id(k).to_variant()),
            )),
        );
    }
    menu.append_section(Some(tr("Tamanho do texto")), &sizes);
    menu
}

// ---------------------------------------------------------------- layout

fn build(app: &gtk::Application, weak: WeakWin, cfg: &config::Config) -> Inner {
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .default_width(1160)
        .default_height(700)
        .title("Burrow")
        .build();
    window.add_css_class("burrow");
    // Barra de título vazia = janela com decoração própria (CSD), sem a do sistema.
    window.set_titlebar(Some(&gtk::Box::new(gtk::Orientation::Horizontal, 0)));

    // ---- header
    let back_btn = tb_button(icons::BACK, tr("Voltar (Alt+←)"), 16);
    let fwd_btn = tb_button(icons::FORWARD, tr("Avançar (Alt+→)"), 16);
    let title = gtk::Label::builder()
        .xalign(0.0)
        .hexpand(true)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    title.add_css_class("place-title");
    let seg = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    seg.add_css_class("segmented");
    let b_icons = seg_button(icons::GRID, tr("Ícones (Ctrl+1)"));
    let b_list = seg_button(icons::LIST, tr("Lista (Ctrl+2)"));
    let b_cols = seg_button(icons::COLUMNS, tr("Colunas (Ctrl+3)"));
    b_list.set_group(Some(&b_icons));
    b_cols.set_group(Some(&b_icons));
    let b_prev = gtk::Button::builder()
        .child(&Canvas::icon(icons::EYE, 16, 1.8))
        .tooltip_text(tr("Prévia rápida (Espaço)"))
        .build();
    b_prev.add_css_class("seg");
    b_prev.set_action_name(Some("win.preview"));
    for b in [
        b_icons.upcast_ref::<gtk::Widget>(),
        b_list.upcast_ref(),
        b_cols.upcast_ref(),
        b_prev.upcast_ref(),
    ] {
        seg.append(b);
    }
    // Arquivos ocultos (que começam com "."): ligado = mostrando.
    let hidden_btn = gtk::ToggleButton::builder()
        .child(&hidden_icon())
        .tooltip_text(tr("Mostrar arquivos ocultos (Ctrl+H)"))
        .action_name("win.toggle-hidden")
        .build();
    hidden_btn.add_css_class("tb");
    hidden_btn.add_css_class("gap-left");
    let new_folder = tb_button(icons::NEW_FOLDER, tr("Nova pasta (Ctrl+Shift+N)"), 17);
    new_folder.set_action_name(Some("win.new-folder"));
    let more = gtk::MenuButton::builder()
        .child(&dots_icon())
        .tooltip_text(tr("Mais ações"))
        .build();
    more.add_css_class("tb");

    let search = gtk::Text::builder()
        .placeholder_text(tr("Buscar"))
        .width_chars(14)
        .build();
    search.add_css_class("search-text");
    // Busca recolhida num quadrado com a lupa; expande ao clicar/Ctrl+F.
    // Crossfade (não slide): o tamanho muda de uma vez, sem relayout por quadro.
    let search_rev = gtk::Revealer::builder()
        .transition_type(gtk::RevealerTransitionType::Crossfade)
        .transition_duration(120)
        .child(&search)
        .reveal_child(false)
        .build();
    let search_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    search_box.add_css_class("search");
    search_box.add_css_class("collapsed");
    search_box.set_tooltip_text(Some(tr("Buscar (Ctrl+F)")));
    search_box.append(&search_rev);
    search_box.append(&Canvas::icon(icons::SEARCH, 14, 2.0));
    search_rev.set_visible(false);

    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    controls.add_css_class("window-controls");
    for (cls, tip, glyph) in [
        ("wc-min", "Minimizar", icons::MINUS),
        ("wc-max", "Maximizar", icons::PLUS),
        ("wc-close", "Fechar", icons::CLOSE),
    ] {
        // O símbolo aparece ao passar o mouse sobre o grupo (CSS).
        let icon = Canvas::icon(glyph, 13, 2.6);
        icon.add_css_class("wc-glyph");
        let b = gtk::Button::builder()
            .child(&icon)
            .tooltip_text(tr(tip))
            .valign(gtk::Align::Center)
            .build();
        b.set_cursor_from_name(Some("pointer"));
        b.add_css_class("wc");
        b.add_css_class(cls);
        let wnd = window.downgrade();
        b.connect_clicked(move |_| {
            let Some(w) = wnd.upgrade() else { return };
            match cls {
                "wc-min" => w.minimize(),
                "wc-max" => {
                    if w.is_maximized() {
                        w.unmaximize()
                    } else {
                        w.maximize()
                    }
                }
                _ => w.close(),
            }
        });
        controls.append(&b);
    }

    let header = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    header.add_css_class("header");
    for w in [
        back_btn.upcast_ref::<gtk::Widget>(),
        fwd_btn.upcast_ref(),
        title.upcast_ref(),
        seg.upcast_ref(),
        hidden_btn.upcast_ref(),
        new_folder.upcast_ref(),
        more.upcast_ref(),
        search_box.upcast_ref(),
        controls.upcast_ref(),
    ] {
        // Itens centralizados: sem isso botões e busca esticam até 52 px.
        w.set_valign(gtk::Align::Center);
        header.append(w);
    }
    let handle = gtk::WindowHandle::builder().child(&header).build();

    // ---- modelos
    let dir = Directory::new();
    let w = weak.clone();
    let filter = gtk::CustomFilter::new(move |o| {
        let Some(win) = w.upgrade() else { return true };
        let i = &win.0;
        let item = o.downcast_ref::<FileItem>().expect("FileItem");
        if !i.show_hidden.get() && item.is_hidden() && !i.dir.is_search() {
            return false;
        }
        let tf = i.tag_filter.get();
        if tf != 0 && item.tag() != tf {
            return false;
        }
        let q = i.query.borrow();
        q.is_empty()
            || i.dir.is_search()
            || item.with_name(|n| n.to_lowercase().contains(q.as_str()))
    });
    let filtered = gtk::FilterListModel::new(Some(dir.store().clone()), Some(filter.clone()));
    let (list_scroller, list) = list_view::new(&weak);
    let sorter = gtk::MultiSorter::new();
    sorter.append(crate::model::sort::dirs_first());
    if let Some(s) = list.sorter() {
        sorter.append(s);
    }
    let sorted = gtk::SortListModel::new(Some(filtered), Some(sorter));
    let sel = gtk::MultiSelection::new(Some(sorted.clone()));
    let (icons_scroller, grid) = icon_view::new(&sel, &weak);
    icon_view::attach_background(&list, &sel, &weak);
    let columns = ColumnBrowser::new(&weak);

    let stack = gtk::Stack::new();
    stack.add_named(&icons_scroller, Some("icons"));
    stack.add_named(&list_scroller, Some("list"));
    stack.add_named(&columns.root, Some("columns"));
    stack.set_vexpand(true);
    // Não homogêneo: páginas ocultas não são medidas (medir a altura natural
    // de um GridView oculto instanciaria um widget por arquivo).
    stack.set_hhomogeneous(false);
    stack.set_vhomogeneous(false);

    let empty = EmptyState::new();
    let content = gtk::Overlay::builder().child(&stack).vexpand(true).build();
    content.add_css_class("content");
    content.add_overlay(&empty.canvas);
    empty.canvas.set_visible(false);
    let progress = LiquidProgress::new();
    progress.canvas.set_valign(gtk::Align::End);
    content.add_overlay(&progress.canvas);

    // ---- rodapé
    let path_bar = PathBar::new();
    let status = gtk::Label::new(None);
    status.add_css_class("status");
    let footer = gtk::Box::new(gtk::Orientation::Vertical, 0);
    footer.add_css_class("footer");
    footer.append(&path_bar.root);
    footer.append(&status);

    let main = gtk::Box::new(gtk::Orientation::Vertical, 0);
    main.set_hexpand(true);
    main.add_css_class("main");
    main.append(&handle);
    main.append(&content);
    main.append(&footer);

    let sidebar = Sidebar::new();
    let body = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    body.append(&sidebar.root);
    body.append(&main);

    let fx = FxLayer::new();
    let root = gtk::Overlay::builder().child(&body).build();
    root.add_css_class("root");
    root.set_overflow(gtk::Overflow::Hidden);
    root.add_overlay(fx.widget());
    window.set_child(Some(&root));

    // O menu é montado ao abrir (montar o PopoverMenu com os submenus
    // custava ~30 ms na partida) e desmontado quando o conteúdo muda.
    more.set_create_popup_func(|b| b.set_menu_model(Some(&more_menu(false))));
    let m = more.downgrade();
    theme::connect_list_changed(move || {
        if let Some(m) = m.upgrade() {
            m.set_menu_model(None::<&gio::MenuModel>);
        }
    });

    let view_btns = vec![
        (View::Icons, b_icons),
        (View::List, b_list),
        (View::Columns, b_cols),
    ];
    Inner {
        window,
        root,
        sidebar,
        title,
        back_btn,
        fwd_btn,
        view_btns,
        search,
        search_box,
        search_rev,
        more,
        stack,
        grid,
        list,
        columns,
        empty,
        quick: Default::default(),
        flip_pending: Cell::new(false),
        fx,
        progress,
        path_bar,
        status,
        dir,
        filter,
        sorted,
        sel,
        history: RefCell::default(),
        future: RefCell::default(),
        location: RefCell::default(),
        view: Cell::new(View::from_name(&cfg.view)),
        show_hidden: Cell::new(cfg.show_hidden),
        query: RefCell::default(),
        tag_filter: Cell::new(0),
        free: RefCell::default(),
        col_sel: RefCell::default(),
        typeahead: RefCell::new((String::new(), 0)),
        konami: RefCell::default(),
        cut: RefCell::default(),
        pending_select: RefCell::default(),
        flash_until: Cell::new(0),
    }
}

/// Medições (`BURROW_PERF=1`): imprime em stderr o tempo real (µs desde a
/// época) do primeiro quadro pintado, dos primeiros itens e do fim da
/// listagem. `BURROW_PERF=exit` fecha depois de listar.
mod perf {
    use super::{DirEvent, Win};
    use gtk::{glib, prelude::*};
    use std::cell::Cell;

    thread_local! {
        static ON: Cell<bool> = const { Cell::new(false) };
        static START: Cell<i64> = const { Cell::new(0) };
        static FIRST: Cell<bool> = const { Cell::new(false) };
        static NAVIGATED: Cell<bool> = const { Cell::new(false) };
    }

    pub fn install(win: &Win) {
        ON.with(|o| o.set(true));
        win.0.window.connect_map(|w| {
            let Some(clock) = w.frame_clock() else { return };
            let id: std::rc::Rc<Cell<Option<glib::SignalHandlerId>>> = Default::default();
            let id2 = id.clone();
            let h = clock.connect_after_paint(move |c| {
                eprintln!("perf first_frame_us={}", glib::real_time());
                if let Some(h) = id2.take() {
                    c.disconnect(h);
                }
            });
            id.set(Some(h));
        });
    }

    pub fn dir_event(win: &Win, ev: &DirEvent) {
        if !ON.with(Cell::get) {
            return;
        }
        match ev {
            DirEvent::Started => {
                START.with(|s| s.set(glib::monotonic_time()));
                FIRST.with(|f| f.set(false));
            }
            DirEvent::Finished => {
                let dt = glib::monotonic_time() - START.with(Cell::get);
                let mut kids = 0;
                let mut c = win.0.grid.first_child();
                while let Some(w) = c {
                    kids += 1;
                    c = w.next_sibling();
                }
                eprintln!(
                    "perf list_done_ms={:.1} items={} grid_children={} live_tiles={}",
                    dt as f64 / 1000.0,
                    win.0.dir.store().n_items(),
                    kids,
                    super::live_tiles().len()
                );
                // Mede uma navegação "a quente" (depois da partida).
                if let Some(nav) = std::env::var_os("BURROW_PERF_NAV") {
                    if !NAVIGATED.with(|n| n.replace(true)) {
                        let (w, f) = (win.clone(), gtk::gio::File::for_path(nav));
                        glib::timeout_add_local_once(
                            std::time::Duration::from_millis(300),
                            move || w.navigate(&f, true),
                        );
                        return;
                    }
                }
                if std::env::var("BURROW_PERF").as_deref() == Ok("exit") {
                    let w = win.0.window.clone();
                    glib::timeout_add_local_once(
                        std::time::Duration::from_millis(1500),
                        move || w.close(),
                    );
                }
            }
            _ => {}
        }
    }

    pub fn items(win: &Win) {
        if ON.with(Cell::get) && !FIRST.with(|f| f.replace(true)) && win.0.sorted.n_items() > 0 {
            let dt = glib::monotonic_time() - START.with(Cell::get);
            eprintln!(
                "perf first_items_ms={:.1} n={}",
                dt as f64 / 1000.0,
                win.0.sorted.n_items()
            );
        }
    }
}
