//! `FileItem`: um arquivo da listagem. Campos simples em `Cell`/`RefCell`;
//! quem desenha escuta o sinal `changed` (renomeado, etiqueta, miniatura…).

use crate::i18n::tr;
use crate::theme;
use gtk::{gdk, gio, glib, prelude::*, subclass::prelude::*};
use std::cell::{Cell, OnceCell, RefCell};
use std::sync::OnceLock;

/// Atributos pedidos na listagem — só o necessário para exibir e ordenar.
pub const ATTRS: &str = "standard::name,standard::display-name,standard::type,standard::size,\
standard::is-hidden,standard::is-backup,standard::fast-content-type,\
standard::target-uri,time::modified,xattr::xdg.tags";

mod imp {
    use super::*;
    use glib::subclass::Signal;

    #[derive(Default)]
    pub struct FileItem {
        pub file: OnceCell<gio::File>,
        pub target: RefCell<Option<gio::File>>,
        pub name: RefCell<String>,
        pub is_dir: Cell<bool>,
        pub hidden: Cell<bool>,
        pub size: Cell<u64>,
        pub mtime: Cell<i64>,
        pub ctype: RefCell<String>,
        /// O conteúdo já foi examinado para refinar um tipo genérico.
        pub sniffed: Cell<bool>,
        pub kind: RefCell<Option<String>>,
        pub tags: RefCell<String>,
        pub tag: Cell<u8>,
        pub thumb: RefCell<Option<gdk::Texture>>,
        pub thumb_state: Cell<u8>,
        /// Momento (ms monotônico) em que surgiu por monitor/operação.
        pub born: Cell<i64>,
        /// Animação de "nascimento": 0 nenhuma, 1 brotar (nova pasta), 2 surgir.
        pub birth: Cell<u8>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for FileItem {
        const NAME: &'static str = "BurrowFileItem";
        type Type = super::FileItem;
    }

    impl ObjectImpl for FileItem {
        fn signals() -> &'static [Signal] {
            static S: OnceLock<Vec<Signal>> = OnceLock::new();
            S.get_or_init(|| vec![Signal::builder("changed").build()])
        }

        // Propriedades só-leitura usadas pelos sorters nativos do GTK
        // (`StringSorter`/`NumericSorter`), que pré-calculam chaves de
        // ordenação em C em vez de chamar Rust a cada comparação.
        fn properties() -> &'static [glib::ParamSpec] {
            static P: OnceLock<Vec<glib::ParamSpec>> = OnceLock::new();
            P.get_or_init(|| {
                vec![
                    glib::ParamSpecString::builder("name").read_only().build(),
                    glib::ParamSpecBoolean::builder("is-dir")
                        .read_only()
                        .build(),
                    glib::ParamSpecUInt64::builder("size").read_only().build(),
                    glib::ParamSpecInt64::builder("mtime").read_only().build(),
                    glib::ParamSpecString::builder("kind").read_only().build(),
                ]
            })
        }

        fn property(&self, _id: usize, pspec: &glib::ParamSpec) -> glib::Value {
            let obj = self.obj();
            match pspec.name() {
                "name" => self.name.borrow().to_value(),
                "is-dir" => self.is_dir.get().to_value(),
                "size" => self.size.get().to_value(),
                "mtime" => self.mtime.get().to_value(),
                "kind" => obj.kind().to_value(),
                _ => unreachable!(),
            }
        }
    }
}

glib::wrapper! {
    pub struct FileItem(ObjectSubclass<imp::FileItem>);
}

pub const THUMB_NONE: u8 = 0;
pub const THUMB_LOADING: u8 = 1;
pub const THUMB_DONE: u8 = 2;

impl FileItem {
    pub fn from_info(parent: &gio::File, info: &gio::FileInfo) -> Self {
        let item: Self = glib::Object::new();
        let _ = item.imp().file.set(parent.child(info.name()));
        item.apply(info);
        item
    }

    pub fn for_file(file: gio::File, info: &gio::FileInfo) -> Self {
        let item: Self = glib::Object::new();
        let _ = item.imp().file.set(file);
        item.apply(info);
        item
    }

    /// Atualiza os campos a partir de um `FileInfo` (sem emitir sinal).
    pub fn apply(&self, info: &gio::FileInfo) {
        let imp = self.imp();
        let name = info.display_name().to_string();
        imp.name.replace(name);
        imp.is_dir.set(info.file_type() == gio::FileType::Directory);
        imp.hidden.set(info.is_hidden() || info.is_backup());
        imp.size.set(info.size().max(0) as u64);
        imp.mtime.set(
            info.modification_date_time()
                .map(|d| d.to_unix())
                .unwrap_or(0),
        );
        let ct = info
            .attribute_string("standard::fast-content-type")
            .or_else(|| info.content_type())
            .map(|s| s.to_string())
            .unwrap_or_default();
        imp.ctype.replace(ct);
        imp.kind.replace(None);
        imp.target.replace(
            info.attribute_string("standard::target-uri")
                .map(|u| gio::File::for_uri(&u)),
        );
        let tags = info
            .attribute_string("xattr::xdg.tags")
            .map(|s| s.to_string())
            .unwrap_or_default();
        self.set_tags_raw(tags);
    }

    pub fn file(&self) -> &gio::File {
        self.imp().file.get().expect("FileItem sem arquivo")
    }

    /// O arquivo "de verdade" (destino de atalhos em recent:/// etc.).
    pub fn real_file(&self) -> gio::File {
        self.imp()
            .target
            .borrow()
            .clone()
            .unwrap_or_else(|| self.file().clone())
    }

    pub fn name(&self) -> String {
        self.imp().name.borrow().clone()
    }

    pub fn with_name<R>(&self, f: impl FnOnce(&str) -> R) -> R {
        f(&self.imp().name.borrow())
    }

    pub fn is_dir(&self) -> bool {
        self.imp().is_dir.get()
    }
    pub fn is_hidden(&self) -> bool {
        self.imp().hidden.get()
    }
    pub fn size(&self) -> u64 {
        self.imp().size.get()
    }
    pub fn mtime(&self) -> i64 {
        self.imp().mtime.get()
    }
    pub fn content_type(&self) -> String {
        self.imp().ctype.borrow().clone()
    }

    /// A listagem usa o tipo pelo nome (sem abrir cada arquivo, o que
    /// custava ~40% do tempo). Sem extensão o tipo fica genérico.
    pub fn type_is_generic(&self) -> bool {
        let imp = self.imp();
        !imp.is_dir.get()
            && !imp.sniffed.get()
            && matches!(imp.ctype.borrow().as_str(), "" | "application/octet-stream")
    }

    /// Examina o conteúdo (uma vez, em background) para refinar um tipo
    /// genérico; avisa `changed` se mudou. Devolve o tipo final.
    pub async fn resolve_type(&self) -> String {
        if !self.type_is_generic() {
            return self.content_type();
        }
        let sniffed = self
            .real_file()
            .query_info_future(
                "standard::content-type",
                gio::FileQueryInfoFlags::NONE,
                glib::Priority::LOW,
            )
            .await
            .ok()
            .and_then(|info| info.content_type());
        let imp = self.imp();
        imp.sniffed.set(true);
        if let Some(ct) = sniffed.filter(|ct| *ct != *imp.ctype.borrow()) {
            imp.ctype.replace(ct.to_string());
            imp.kind.replace(None);
            self.notify("kind");
            self.notify_changed();
        }
        self.content_type()
    }

    /// Descrição do tipo ("Imagem PNG", "Pasta"…), calculada sob demanda.
    pub fn kind(&self) -> String {
        if self.is_dir() {
            return tr("Pasta").into();
        }
        self.imp()
            .kind
            .borrow_mut()
            .get_or_insert_with(|| {
                let ct = self.imp().ctype.borrow();
                if ct.is_empty() {
                    tr("Documento").into()
                } else {
                    gio::content_type_get_description(&ct).to_string()
                }
            })
            .clone()
    }

    pub fn tag(&self) -> u8 {
        self.imp().tag.get()
    }

    pub fn tags_raw(&self) -> String {
        self.imp().tags.borrow().clone()
    }

    pub fn set_tags_raw(&self, raw: String) {
        let tag = raw
            .split(',')
            .filter_map(|t| {
                theme::TAGS
                    .iter()
                    .position(|(n, _)| n.eq_ignore_ascii_case(t.trim()))
            })
            .next()
            .map(|i| i as u8 + 1)
            .unwrap_or(0);
        self.imp().tag.set(tag);
        self.imp().tags.replace(raw);
    }

    pub fn thumb(&self) -> Option<gdk::Texture> {
        self.imp().thumb.borrow().clone()
    }

    pub fn thumb_state(&self) -> u8 {
        self.imp().thumb_state.get()
    }

    pub fn set_thumb_state(&self, s: u8) {
        self.imp().thumb_state.set(s);
    }

    pub fn set_thumb(&self, t: Option<gdk::Texture>) {
        self.imp().thumb.replace(t);
        self.notify_changed();
    }

    /// Vale a pena procurar miniatura?
    pub fn wants_thumb(&self) -> bool {
        if self.is_dir() {
            return false;
        }
        let ct = self.imp().ctype.borrow();
        ct.starts_with("image/") || ct.starts_with("video/") || ct.as_str() == "application/pdf"
    }

    pub fn mark_born(&self, birth: u8) {
        self.imp().born.set(crate::anim::now_ms());
        self.imp().birth.set(birth);
    }

    /// Consome a animação de nascimento pendente (se recente).
    pub fn take_birth(&self) -> u8 {
        let imp = self.imp();
        let b = imp.birth.replace(0);
        if b != 0 && crate::anim::now_ms() - imp.born.get() < 1500 {
            b
        } else {
            0
        }
    }

    pub fn notify_changed(&self) {
        self.emit_by_name::<()>("changed", &[]);
    }

    pub fn connect_changed<F: Fn(&Self) + 'static>(&self, f: F) -> glib::SignalHandlerId {
        self.connect_local("changed", false, move |args| {
            let obj = args[0].get::<Self>().expect("FileItem");
            f(&obj);
            None
        })
    }
}
