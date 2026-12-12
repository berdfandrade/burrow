//! Listagem assíncrona de uma pasta em lotes, monitoramento com aplicação de
//! diferenças no modelo e busca recursiva em background. Nada de I/O na
//! thread principal: tudo passa pelos `*_future` do GIO.

use super::file_item::{FileItem, ATTRS};
use crate::ops::tags;
use gtk::{gio, glib, prelude::*};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

const BATCH: i32 = 200;
const FIRST_BATCH: i32 = 64;
const FLUSH_MS: i64 = 100;
const MAX_RESULTS: u32 = 3000;

pub enum DirEvent {
    Started,
    Finished,
    Error(glib::Error),
    SearchFinished,
}

type Listener = Box<dyn Fn(&DirEvent)>;

type ChangeHook = Box<dyn Fn(u32, u32)>;

struct Inner {
    store: gio::ListStore,
    location: RefCell<Option<gio::File>>,
    task: RefCell<Option<glib::JoinHandle<()>>>,
    monitor: RefCell<Option<gio::FileMonitor>>,
    loading: Cell<bool>,
    searching: Cell<bool>,
    listener: RefCell<Option<Listener>>,
    /// Arquivos que vamos criar/renomear e a animação de nascimento deles.
    expect: RefCell<Vec<(gio::File, u8)>>,
    /// Chamado a cada mudança da lista *antes* das views a verem (FLIP).
    before_change: RefCell<Option<ChangeHook>>,
}

#[derive(Clone)]
pub struct Directory(Rc<Inner>);

impl Default for Directory {
    fn default() -> Self {
        Self(Rc::new(Inner {
            store: gio::ListStore::new::<FileItem>(),
            location: RefCell::default(),
            task: RefCell::default(),
            monitor: RefCell::default(),
            loading: Cell::new(false),
            searching: Cell::new(false),
            listener: RefCell::default(),
            expect: RefCell::default(),
            before_change: RefCell::default(),
        }))
    }
}

impl Directory {
    pub fn new() -> Self {
        let d = Self::default();
        // Conectado antes de qualquer modelo derivado: roda enquanto os
        // widgets ainda mostram o arranjo antigo.
        let w = Rc::downgrade(&d.0);
        d.0.store
            .connect_items_changed(move |_, _, removed, added| {
                if let Some(i) = w.upgrade() {
                    if let Some(f) = i.before_change.borrow().as_ref() {
                        f(removed, added);
                    }
                }
            });
        d
    }

    /// `f(removidos, adicionados)` antes das views verem a mudança.
    pub fn set_before_change(&self, f: impl Fn(u32, u32) + 'static) {
        self.0.before_change.replace(Some(Box::new(f)));
    }

    /// Tira o item da lista já (a operação de arquivo vem em seguida);
    /// devolve-o para `restore` caso ela falhe.
    pub fn remove_now(&self, file: &gio::File) -> Option<FileItem> {
        let i = find_index(&self.0, file)?;
        let item = self.0.store.item(i).and_downcast();
        self.0.store.remove(i);
        item
    }

    /// Devolve um item tirado com `remove_now` (se ainda for desta pasta).
    pub fn restore(&self, item: &FileItem) {
        let here = self.0.location.borrow().clone();
        let mine = item
            .file()
            .parent()
            .zip(here)
            .is_some_and(|(p, h)| p.equal(&h));
        if mine && find_index(&self.0, item.file()).is_none() {
            self.0.store.append(item);
        }
    }

    pub fn store(&self) -> &gio::ListStore {
        &self.0.store
    }

    pub fn location(&self) -> Option<gio::File> {
        self.0.location.borrow().clone()
    }

    pub fn is_loading(&self) -> bool {
        self.0.loading.get()
    }

    pub fn is_search(&self) -> bool {
        self.0.searching.get()
    }

    pub fn set_listener(&self, f: impl Fn(&DirEvent) + 'static) {
        self.0.listener.replace(Some(Box::new(f)));
    }

    fn emit(inner: &Inner, ev: DirEvent) {
        if let Some(l) = inner.listener.borrow().as_ref() {
            l(&ev);
        }
    }

    fn cancel(&self) {
        if let Some(t) = self.0.task.take() {
            t.abort();
        }
        self.0.monitor.take().map(|m| m.cancel());
    }

    pub fn load(&self, file: &gio::File) {
        self.cancel();
        self.0.loading.set(true);
        self.0.store.remove_all();
        self.0.location.replace(Some(file.clone()));
        self.0.searching.set(false);
        Self::emit(&self.0, DirEvent::Started);

        let weak = Rc::downgrade(&self.0);
        let file = file.clone();
        self.watch(file.clone());
        let task = glib::spawn_future_local(async move {
            let res = enumerate(&weak, &file).await;
            let Some(inner) = weak.upgrade() else { return };
            inner.loading.set(false);
            match res {
                Ok(()) => Self::emit(&inner, DirEvent::Finished),
                Err(e) => Self::emit(&inner, DirEvent::Error(e)),
            }
        });
        self.0.task.replace(Some(task));
    }

    /// Recarrega a pasta atual (ex.: ao sair da busca recursiva).
    pub fn reload(&self) {
        if let Some(f) = self.location() {
            self.load(&f);
        }
    }

    fn watch(&self, file: gio::File) {
        // Montar o monitor só registra um watch (inotify/gvfs); é instantâneo.
        let Ok(mon) =
            file.monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE)
        else {
            return;
        };
        let weak = Rc::downgrade(&self.0);
        mon.connect_changed(move |_, f, other, ev| {
            let Some(inner) = weak.upgrade() else { return };
            if inner.searching.get() {
                return;
            }
            use gio::FileMonitorEvent as E;
            match ev {
                E::Created | E::MovedIn => add_or_update(&weak, f.clone()),
                E::Deleted | E::MovedOut => remove(&inner, f),
                E::Renamed => {
                    remove(&inner, f);
                    if let Some(o) = other {
                        add_or_update(&weak, o.clone());
                    }
                }
                E::ChangesDoneHint | E::AttributeChanged => add_or_update(&weak, f.clone()),
                _ => {}
            }
        });
        self.0.monitor.replace(Some(mon));
    }

    /// Busca recursiva por nome a partir de `root`, em background.
    pub fn search(&self, root: &gio::File, query: &str, include_hidden: bool) {
        self.cancel();
        self.0.store.remove_all();
        self.0.loading.set(true);
        self.0.searching.set(true);
        Self::emit(&self.0, DirEvent::Started);
        let weak = Rc::downgrade(&self.0);
        let root = root.clone();
        let q = query.to_lowercase();
        let task = glib::spawn_future_local(async move {
            let mut queue = std::collections::VecDeque::from([root]);
            let mut found = 0u32;
            while let Some(dir) = queue.pop_front() {
                let Ok(en) = dir
                    .enumerate_children_future(
                        ATTRS,
                        gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS,
                        glib::Priority::LOW,
                    )
                    .await
                else {
                    continue;
                };
                loop {
                    let Ok(infos) = en.next_files_future(BATCH, glib::Priority::LOW).await else {
                        break;
                    };
                    if infos.is_empty() {
                        break;
                    }
                    let Some(inner) = weak.upgrade() else { return };
                    let mut hits = Vec::new();
                    for info in &infos {
                        let hidden = info.is_hidden() || info.is_backup();
                        if hidden && !include_hidden {
                            continue;
                        }
                        if info.file_type() == gio::FileType::Directory {
                            queue.push_back(dir.child(info.name()));
                        }
                        if info.display_name().to_lowercase().contains(&q) {
                            let item = FileItem::from_info(&dir, info);
                            tags::apply_fallback(&item);
                            hits.push(item);
                        }
                    }
                    found += hits.len() as u32;
                    inner.store.extend_from_slice(&hits);
                    if found >= MAX_RESULTS {
                        queue.clear();
                        break;
                    }
                }
            }
            if let Some(inner) = weak.upgrade() {
                inner.loading.set(false);
                Self::emit(&inner, DirEvent::SearchFinished);
            }
        });
        self.0.task.replace(Some(task));
    }

    /// Quando `file` aparecer no modelo, usar a animação `birth`.
    pub fn expect(&self, file: &gio::File, birth: u8) {
        let mut e = self.0.expect.borrow_mut();
        e.retain(|(f, _)| !f.equal(file));
        e.push((file.clone(), birth));
        if e.len() > 64 {
            e.remove(0);
        }
    }

    pub fn find(&self, file: &gio::File) -> Option<FileItem> {
        find_index(&self.0, file)
            .and_then(|i| self.0.store.item(i))
            .and_downcast()
    }

    /// Insere um item já conhecido (ex.: criado por uma operação nossa) para
    /// ele aparecer antes do monitor avisar.
    pub fn insert_now(&self, file: &gio::File, birth: u8) {
        let weak = Rc::downgrade(&self.0);
        let file = file.clone();
        glib::spawn_future_local(async move {
            if let Ok(info) = file
                .query_info_future(
                    ATTRS,
                    gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS,
                    glib::Priority::HIGH,
                )
                .await
            {
                let Some(inner) = weak.upgrade() else { return };
                if find_index(&inner, &file).is_none() {
                    let birth = take_expect(&inner, &file).unwrap_or(birth);
                    let item = FileItem::for_file(file, &info);
                    item.mark_born(birth);
                    inner.store.append(&item);
                }
            }
        });
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Some(t) = self.task.take() {
            t.abort();
        }
        if let Some(m) = self.monitor.take() {
            m.cancel();
        }
    }
}

fn take_expect(inner: &Inner, file: &gio::File) -> Option<u8> {
    let mut e = inner.expect.borrow_mut();
    let i = e.iter().position(|(f, _)| f.equal(file))?;
    Some(e.remove(i).1)
}

async fn enumerate(weak: &Weak<Inner>, file: &gio::File) -> Result<(), glib::Error> {
    let en = file
        .enumerate_children_future(ATTRS, gio::FileQueryInfoFlags::NONE, glib::Priority::HIGH)
        .await?;
    // O primeiro lote entra na hora (primeiros itens rápidos); depois os
    // lotes são acumulados e entregues no máximo a cada FLUSH_MS. Cada
    // `items-changed` custa um relayout/rebind das views, então 10.000
    // arquivos viram poucas dezenas de eventos em vez de centenas.
    let mut n = FIRST_BATCH;
    let mut pending: Vec<FileItem> = Vec::new();
    let mut last_flush = 0i64;
    let flush = |pending: &mut Vec<FileItem>| -> bool {
        let Some(inner) = weak.upgrade() else {
            return false;
        };
        if !pending.is_empty() {
            inner.store.extend_from_slice(pending);
            pending.clear();
        }
        true
    };
    loop {
        let infos = en.next_files_future(n, glib::Priority::DEFAULT).await?;
        if infos.is_empty() {
            flush(&mut pending);
            return Ok(());
        }
        pending.extend(infos.iter().map(|i| {
            let item = FileItem::from_info(file, i);
            tags::apply_fallback(&item);
            item
        }));
        let now = glib::monotonic_time() / 1000;
        if last_flush == 0 || now - last_flush >= FLUSH_MS {
            if !flush(&mut pending) {
                return Ok(());
            }
            last_flush = now;
        }
        n = BATCH;
    }
}

fn find_index(inner: &Inner, file: &gio::File) -> Option<u32> {
    let store = &inner.store;
    (0..store.n_items()).find(|&i| {
        store
            .item(i)
            .and_downcast_ref::<FileItem>()
            .is_some_and(|it| it.file().equal(file))
    })
}

fn remove(inner: &Inner, file: &gio::File) {
    if let Some(i) = find_index(inner, file) {
        inner.store.remove(i);
    }
}

fn add_or_update(weak: &Weak<Inner>, file: gio::File) {
    let weak = weak.clone();
    glib::spawn_future_local(async move {
        let Ok(info) = file
            .query_info_future(
                ATTRS,
                gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS,
                glib::Priority::DEFAULT,
            )
            .await
        else {
            return;
        };
        let Some(inner) = weak.upgrade() else { return };
        // Arquivo pertence mesmo a esta pasta?
        let here = inner.location.borrow().clone();
        if !file.parent().zip(here).is_some_and(|(p, h)| p.equal(&h)) {
            return;
        }
        match find_index(&inner, &file)
            .and_then(|i| inner.store.item(i))
            .and_downcast::<FileItem>()
        {
            Some(item) => {
                item.apply(&info);
                tags::apply_fallback(&item);
                item.notify_changed();
            }
            None => {
                let birth = take_expect(&inner, &file).unwrap_or(2);
                let item = FileItem::for_file(file, &info);
                tags::apply_fallback(&item);
                item.mark_born(birth);
                inner.store.append(&item);
            }
        }
    });
}
