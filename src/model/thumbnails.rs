//! Miniaturas freedesktop sob demanda: só para itens visíveis (pedidos no
//! bind, cancelados no unbind), em background, no máximo 3 por vez.
//! Lê `~/.cache/thumbnails/{normal,large,…}/MD5(uri).png` primeiro; gera
//! (e grava no cache, conforme a especificação) apenas para imagens.
//! Um LRU limita quantas texturas ficam em memória.

use super::file_item::{FileItem, THUMB_DONE, THUMB_LOADING, THUMB_NONE};
use gtk::{gdk, gdk_pixbuf::Pixbuf, gio, glib, prelude::*};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::PathBuf;

const MAX_IN_FLIGHT: usize = 3;
const MAX_CACHED: usize = 240;

struct Job {
    item: glib::WeakRef<FileItem>,
    size: i32,
}

thread_local! {
    static QUEUE: RefCell<VecDeque<Job>> = const { RefCell::new(VecDeque::new()) };
    static IN_FLIGHT: Cell<usize> = const { Cell::new(0) };
    static LRU: RefCell<VecDeque<glib::WeakRef<FileItem>>> = const { RefCell::new(VecDeque::new()) };
}

/// Pede a miniatura de `item` com lado máximo `size` px.
pub fn request(item: &FileItem, size: i32) {
    if item.thumb_state() != THUMB_NONE || !item.wants_thumb() {
        return;
    }
    item.set_thumb_state(THUMB_LOADING);
    QUEUE.with(|q| {
        q.borrow_mut().push_back(Job {
            item: item.downgrade(),
            size,
        })
    });
    pump();
}

/// Item saiu da tela: se ainda não começou, desiste.
pub fn cancel(item: &FileItem) {
    if item.thumb_state() != THUMB_LOADING {
        return;
    }
    let removed = QUEUE.with(|q| {
        let mut q = q.borrow_mut();
        let before = q.len();
        q.retain(|j| j.item.upgrade().is_some_and(|i| &i != item));
        before != q.len()
    });
    if removed {
        item.set_thumb_state(THUMB_NONE);
    }
}

fn pump() {
    while IN_FLIGHT.with(Cell::get) < MAX_IN_FLIGHT {
        let Some(job) = QUEUE.with(|q| q.borrow_mut().pop_front()) else {
            return;
        };
        let Some(item) = job.item.upgrade() else {
            continue;
        };
        IN_FLIGHT.with(|c| c.set(c.get() + 1));
        let file = item.real_file();
        let uri = file.uri().to_string();
        let path = file.path();
        let mtime = item.mtime();
        let is_image = item.content_type().starts_with("image/");
        let size = job.size;
        let weak = item.downgrade();
        glib::spawn_future_local(async move {
            let px = gio::spawn_blocking(move || {
                load(&uri, path, mtime, is_image, size).map(|p| Pixels::from_pixbuf(&p))
            })
            .await
            .ok()
            .flatten();
            IN_FLIGHT.with(|c| c.set(c.get() - 1));
            if let Some(item) = weak.upgrade() {
                item.set_thumb_state(THUMB_DONE);
                if let Some(px) = px {
                    item.set_thumb(Some(px.texture()));
                    remember(&item);
                }
            }
            pump();
        });
    }
}

fn remember(item: &FileItem) {
    LRU.with(|l| {
        let mut l = l.borrow_mut();
        l.push_back(item.downgrade());
        while l.len() > MAX_CACHED {
            if let Some(old) = l.pop_front().and_then(|w| w.upgrade()) {
                old.set_thumb_state(THUMB_NONE);
                old.set_thumb(None);
            }
        }
    });
}

fn scaled(pb: Pixbuf, size: i32) -> Pixbuf {
    let (w, h) = (pb.width(), pb.height());
    let m = w.max(h);
    if m <= size {
        return pb;
    }
    let k = size as f64 / m as f64;
    pb.scale_simple(
        ((w as f64 * k).round() as i32).max(1),
        ((h as f64 * k).round() as i32).max(1),
        gtk::gdk_pixbuf::InterpType::Bilinear,
    )
    .unwrap_or(pb)
}

/// Roda numa thread do pool do GLib.
fn load(uri: &str, path: Option<PathBuf>, mtime: i64, is_image: bool, size: i32) -> Option<Pixbuf> {
    let md5 = glib::compute_checksum_for_string(glib::ChecksumType::Md5, uri)?;
    let base = glib::user_cache_dir().join("thumbnails");
    let name = format!("{md5}.png");
    let wanted = if size > 128 {
        ["large", "x-large", "xx-large", "normal"]
    } else {
        ["normal", "large", "x-large", "xx-large"]
    };
    for dir in wanted {
        if let Ok(pb) = Pixbuf::from_file(base.join(dir).join(&name)) {
            let fresh = pb
                .option("tEXt::Thumb::MTime")
                .map(|m| m.parse::<i64>().ok() == Some(mtime))
                .unwrap_or(true);
            if fresh {
                return Some(scaled(pb, size));
            }
        }
    }
    let path = path?;
    if !is_image || path.starts_with(&base) {
        return None;
    }
    // Gera a miniatura "normal" (128 px) e grava no cache compartilhado.
    let pb = Pixbuf::from_file_at_scale(&path, 128, 128, true).ok()?;
    let dir = base.join("normal");
    if std::fs::create_dir_all(&dir).is_ok() {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&base, std::fs::Permissions::from_mode(0o700));
        let tmp = dir.join(format!(".{md5}.burrow.png"));
        let mt = mtime.to_string();
        if pb
            .savev(
                &tmp,
                "png",
                &[("tEXt::Thumb::URI", uri), ("tEXt::Thumb::MTime", &mt)],
            )
            .is_ok()
        {
            let _ = std::fs::rename(&tmp, dir.join(&name));
        }
    }
    Some(scaled(pb, size))
}

/// Pixels decodificados numa thread de trabalho (o `Pixbuf` não é `Send`;
/// `glib::Bytes` é). A textura é criada na thread principal.
pub struct Pixels {
    bytes: glib::Bytes,
    width: i32,
    height: i32,
    stride: usize,
    alpha: bool,
}

impl Pixels {
    pub fn from_pixbuf(pb: &Pixbuf) -> Self {
        Self {
            bytes: pb.read_pixel_bytes(),
            width: pb.width(),
            height: pb.height(),
            stride: pb.rowstride() as usize,
            alpha: pb.has_alpha(),
        }
    }

    pub fn texture(self) -> gdk::Texture {
        let format = if self.alpha {
            gdk::MemoryFormat::R8g8b8a8
        } else {
            gdk::MemoryFormat::R8g8b8
        };
        gdk::MemoryTexture::new(self.width, self.height, format, &self.bytes, self.stride).upcast()
    }
}
