//! Operações de arquivo assíncronas (GIO) com desfazer: copiar, mover,
//! renomear, lixeira, apagar, nova pasta. A operação acontece na hora; as
//! animações são só a camada visual por cima.

use crate::i18n::tr;
use gtk::{gio, glib, prelude::*};
use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

pub enum Undo {
    /// Locais originais dos arquivos enviados à lixeira.
    Trash(Vec<gio::File>),
    Rename {
        from: gio::File,
        to: gio::File,
    },
    Move(Vec<(gio::File, gio::File)>),
    Copy(Vec<gio::File>),
    NewFolder(gio::File),
}

thread_local! {
    static UNDO: RefCell<Vec<Undo>> = const { RefCell::new(Vec::new()) };
}

fn push(u: Undo) {
    UNDO.with(|s| {
        let mut s = s.borrow_mut();
        s.push(u);
        if s.len() > 50 {
            s.remove(0);
        }
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Transfer {
    /// Mover se for o mesmo sistema de arquivos, senão copiar.
    Auto,
    Copy,
    Move,
}

/// Recebe a fração concluída (0..1) ou `None` ao terminar.
pub type Progress = Rc<dyn Fn(Option<f64>)>;

struct Prog {
    total: Cell<u64>,
    done: Cell<u64>,
    cb: Progress,
}

impl Prog {
    fn report(&self, extra: u64) {
        let t = self.total.get().max(1);
        (self.cb)(Some(((self.done.get() + extra) as f64 / t as f64).min(1.0)));
    }
}

type BoxFut<T> = Pin<Box<dyn Future<Output = Result<T, glib::Error>>>>;

const P: glib::Priority = glib::Priority::DEFAULT;
const NOFOLLOW: gio::FileQueryInfoFlags = gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS;

async fn exists(f: &gio::File) -> bool {
    f.query_info_future("standard::type", NOFOLLOW, P)
        .await
        .is_ok()
}

fn split_ext(name: &str) -> (&str, &str) {
    let lower = name.to_lowercase();
    if lower.ends_with(".tar.gz") || lower.ends_with(".tar.xz") || lower.ends_with(".tar.bz2") {
        let i = lower.rfind(".tar.").unwrap_or(name.len());
        return name.split_at(i);
    }
    match name.rfind('.') {
        Some(i) if i > 0 => name.split_at(i),
        _ => (name, ""),
    }
}

/// Primeiro nome livre em `dir`: "nome", "nome (cópia)", "nome (cópia 2)"…
async fn unique_child(dir: &gio::File, name: &str, suffix: &str) -> gio::File {
    let first = dir.child(name);
    if !exists(&first).await {
        return first;
    }
    let (stem, ext) = split_ext(name);
    for n in 1..1000 {
        let candidate = if n == 1 {
            format!("{stem} ({suffix}){ext}")
        } else {
            format!("{stem} ({suffix} {n}){ext}")
        };
        let f = dir.child(&candidate);
        if !exists(&f).await {
            return f;
        }
    }
    dir.child(format!("{stem} ({suffix} {}){ext}", glib::random_int()))
}

pub async fn new_folder(dir: &gio::File) -> Result<gio::File, glib::Error> {
    let base = tr("Nova pasta");
    let mut f = dir.child(base);
    let mut n = 2;
    while exists(&f).await {
        f = dir.child(format!("{base} {n}"));
        n += 1;
    }
    f.make_directory_future(P).await?;
    push(Undo::NewFolder(f.clone()));
    Ok(f)
}

pub async fn rename(file: &gio::File, new_name: &str) -> Result<gio::File, glib::Error> {
    let to = file.set_display_name_future(new_name, P).await?;
    push(Undo::Rename {
        from: file.clone(),
        to: to.clone(),
    });
    Ok(to)
}

pub async fn trash(files: &[gio::File]) -> Result<usize, glib::Error> {
    let mut done = Vec::new();
    let mut err = None;
    for f in files {
        match f.trash_future(P).await {
            Ok(()) => done.push(f.clone()),
            Err(e) => err = Some(e),
        }
    }
    let n = done.len();
    if n > 0 {
        push(Undo::Trash(done));
    }
    match err {
        Some(e) if n == 0 => Err(e),
        _ => Ok(n),
    }
}

fn delete_rec(f: gio::File) -> BoxFut<()> {
    Box::pin(async move {
        let info = f.query_info_future("standard::type", NOFOLLOW, P).await?;
        if info.file_type() == gio::FileType::Directory {
            let en = f
                .enumerate_children_future("standard::name", NOFOLLOW, P)
                .await?;
            loop {
                let batch = en.next_files_future(100, P).await?;
                if batch.is_empty() {
                    break;
                }
                for i in batch {
                    delete_rec(f.child(i.name())).await?;
                }
            }
        }
        f.delete_future(P).await
    })
}

/// Apaga de vez (sem lixeira). Não entra no desfazer.
pub async fn delete(files: &[gio::File]) -> Result<(), glib::Error> {
    for f in files {
        delete_rec(f.clone()).await?;
    }
    Ok(())
}

fn size_rec(f: gio::File) -> Pin<Box<dyn Future<Output = u64>>> {
    Box::pin(async move {
        let Ok(info) = f
            .query_info_future("standard::type,standard::size", NOFOLLOW, P)
            .await
        else {
            return 0;
        };
        if info.file_type() != gio::FileType::Directory {
            return info.size().max(0) as u64;
        }
        let mut total = 0;
        if let Ok(en) = f
            .enumerate_children_future("standard::name", NOFOLLOW, P)
            .await
        {
            while let Ok(batch) = en.next_files_future(100, P).await {
                if batch.is_empty() {
                    break;
                }
                for i in batch {
                    total += size_rec(f.child(i.name())).await;
                }
            }
        }
        total
    })
}

fn copy_file(src: &gio::File, dst: &gio::File, prog: Rc<Prog>) -> BoxFut<()> {
    let p2 = prog.clone();
    let fut = gio::GioFuture::new(src, {
        let dst = dst.clone();
        move |src: &gio::File, cancellable, send| {
            let p = p2.clone();
            src.copy_async(
                &dst,
                gio::FileCopyFlags::NOFOLLOW_SYMLINKS | gio::FileCopyFlags::ALL_METADATA,
                P,
                Some(cancellable),
                Some(Box::new(move |cur, _| p.report(cur.max(0) as u64))),
                move |res| send.resolve(res),
            );
        }
    });
    let src = src.clone();
    Box::pin(async move {
        fut.await?;
        if let Ok(info) = src.query_info_future("standard::size", NOFOLLOW, P).await {
            prog.done.set(prog.done.get() + info.size().max(0) as u64);
        }
        prog.report(0);
        Ok(())
    })
}

fn copy_rec(src: gio::File, dst: gio::File, prog: Rc<Prog>) -> BoxFut<()> {
    Box::pin(async move {
        let info = src.query_info_future("standard::type", NOFOLLOW, P).await?;
        if info.file_type() != gio::FileType::Directory {
            return copy_file(&src, &dst, prog).await;
        }
        dst.make_directory_future(P).await?;
        let en = src
            .enumerate_children_future("standard::name", NOFOLLOW, P)
            .await?;
        loop {
            let batch = en.next_files_future(100, P).await?;
            if batch.is_empty() {
                return Ok(());
            }
            for i in batch {
                copy_rec(src.child(i.name()), dst.child(i.name()), prog.clone()).await?;
            }
        }
    })
}

async fn same_fs(a: &gio::File, b: &gio::File) -> bool {
    let q = |f: gio::File| async move {
        f.query_info_future("id::filesystem", gio::FileQueryInfoFlags::NONE, P)
            .await
            .ok()
            .and_then(|i| i.attribute_string("id::filesystem").map(|s| s.to_string()))
    };
    match (q(a.clone()).await, q(b.clone()).await) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

async fn move_one(src: &gio::File, dst: &gio::File, prog: &Rc<Prog>) -> Result<(), glib::Error> {
    let fut = gio::GioFuture::new(src, {
        let dst = dst.clone();
        move |src: &gio::File, cancellable, send| {
            src.move_async(
                &dst,
                gio::FileCopyFlags::NOFOLLOW_SYMLINKS | gio::FileCopyFlags::ALL_METADATA,
                P,
                Some(cancellable),
                None,
                move |res| send.resolve(res),
            );
        }
    });
    match fut.await {
        Err(e) if e.matches(gio::IOErrorEnum::WouldRecurse) => {
            // Pasta entre sistemas de arquivos: copia e depois apaga a origem.
            copy_rec(src.clone(), dst.clone(), prog.clone()).await?;
            delete_rec(src.clone()).await
        }
        r => r,
    }
}

/// Copia ou move `files` para dentro de `dest`. Devolve os arquivos criados.
pub async fn transfer(
    files: &[gio::File],
    dest: &gio::File,
    mode: Transfer,
    progress: Progress,
) -> Result<Vec<gio::File>, glib::Error> {
    let Some(first) = files.first() else {
        return Ok(Vec::new());
    };
    let mode = match mode {
        Transfer::Auto if same_fs(first, dest).await => Transfer::Move,
        Transfer::Auto => Transfer::Copy,
        m => m,
    };
    let prog = Rc::new(Prog {
        total: Cell::new(0),
        done: Cell::new(0),
        cb: progress.clone(),
    });
    if mode == Transfer::Copy || !same_fs(first, dest).await {
        let mut total = 0;
        for f in files {
            total += size_rec(f.clone()).await;
        }
        prog.total.set(total);
        prog.report(0);
    }
    let mut created = Vec::new();
    let mut moved = Vec::new();
    let mut result = Ok(());
    for src in files {
        let Some(name) = src.basename() else { continue };
        let name = name.to_string_lossy().to_string();
        let same_dir = src.parent().is_some_and(|p| p.equal(dest));
        if mode == Transfer::Move && same_dir {
            continue;
        }
        // Nunca para dentro de si mesma (copiar assim recursaria sem fim).
        if dest.equal(src) || dest.has_prefix(src) {
            continue;
        }
        let dst = unique_child(dest, &name, tr("cópia")).await;
        let r = match mode {
            Transfer::Move => move_one(src, &dst, &prog).await,
            _ => copy_rec(src.clone(), dst.clone(), prog.clone()).await,
        };
        match r {
            Ok(()) => {
                if mode == Transfer::Move {
                    moved.push((src.clone(), dst.clone()));
                }
                created.push(dst);
            }
            Err(e) => {
                result = Err(e);
                break;
            }
        }
    }
    progress(None);
    if !moved.is_empty() {
        push(Undo::Move(moved));
    } else if !created.is_empty() {
        push(Undo::Copy(created.clone()));
    }
    result.map(|_| created)
}

async fn restore_from_trash(orig: &[gio::File]) -> Result<Vec<gio::File>, glib::Error> {
    let trash = gio::File::for_uri("trash:///");
    let en = trash
        .enumerate_children_future(
            "standard::name,trash::orig-path,trash::deletion-date",
            gio::FileQueryInfoFlags::NONE,
            P,
        )
        .await?;
    let mut entries = Vec::new();
    loop {
        let batch = en.next_files_future(200, P).await?;
        if batch.is_empty() {
            break;
        }
        entries.extend(batch);
    }
    let mut restored = Vec::new();
    for o in orig {
        let Some(path) = o.path() else { continue };
        let best = entries
            .iter()
            .filter(|i| {
                i.attribute_byte_string("trash::orig-path")
                    .is_some_and(|p| std::path::Path::new(p.as_str()) == path)
            })
            .max_by_key(|i| {
                i.attribute_string("trash::deletion-date")
                    .map(|s| s.to_string())
            });
        if let Some(info) = best {
            let src = trash.child(info.name());
            src.move_future(o, gio::FileCopyFlags::NOFOLLOW_SYMLINKS, P)
                .0
                .await?;
            restored.push(o.clone());
        }
    }
    Ok(restored)
}

pub enum Undone {
    /// Arquivos que voltaram da lixeira (para a animação de volta).
    Restored(Vec<gio::File>),
    Other(&'static str),
}

pub async fn undo(progress: Progress) -> Result<Option<Undone>, glib::Error> {
    let Some(u) = UNDO.with(|s| s.borrow_mut().pop()) else {
        return Ok(None);
    };
    match u {
        Undo::Trash(files) => Ok(Some(Undone::Restored(restore_from_trash(&files).await?))),
        Undo::Rename { from, to } => {
            if let Some(name) = from.basename() {
                to.set_display_name_future(&name.to_string_lossy(), P)
                    .await?;
            }
            Ok(Some(Undone::Other("Renomeação desfeita")))
        }
        Undo::Move(pairs) => {
            let prog = Rc::new(Prog {
                total: Cell::new(1),
                done: Cell::new(0),
                cb: progress.clone(),
            });
            for (from, to) in pairs.iter().rev() {
                move_one(to, from, &prog).await?;
            }
            progress(None);
            Ok(Some(Undone::Other("Movimentação desfeita")))
        }
        Undo::Copy(created) => {
            for f in &created {
                f.trash_future(P).await?;
            }
            Ok(Some(Undone::Other("Cópia desfeita (cópias na lixeira)")))
        }
        Undo::NewFolder(f) => {
            f.delete_future(P).await?;
            Ok(Some(Undone::Other("Nova pasta desfeita")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("burrow-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn noop() -> Progress {
        Rc::new(|_| {})
    }

    fn run<F: Future>(f: F) -> F::Output {
        glib::MainContext::new().block_on(f)
    }

    #[test]
    fn copy_move_rename_undo() {
        let root = tmp("ops");
        let src = root.join("src");
        let dst = root.join("dst");
        std::fs::create_dir_all(src.join("sub/deep")).unwrap();
        std::fs::create_dir_all(&dst).unwrap();
        std::fs::write(src.join("a.txt"), "olá").unwrap();
        std::fs::write(src.join("sub/deep/b.tar.gz"), vec![7u8; 4096]).unwrap();
        let f = |p: &std::path::Path| gio::File::for_path(p);

        run(async {
            // Cópia para a mesma pasta gera "(cópia)" preservando a extensão.
            let out = transfer(&[f(&src.join("a.txt"))], &f(&src), Transfer::Copy, noop())
                .await
                .unwrap();
            assert_eq!(
                out[0].basename().unwrap(),
                std::path::Path::new("a (cópia).txt")
            );
            let out = transfer(&[f(&src.join("a.txt"))], &f(&src), Transfer::Copy, noop())
                .await
                .unwrap();
            assert_eq!(
                out[0].basename().unwrap(),
                std::path::Path::new("a (cópia 2).txt")
            );

            // Cópia recursiva de pasta.
            transfer(&[f(&src.join("sub"))], &f(&dst), Transfer::Copy, noop())
                .await
                .unwrap();
            assert_eq!(
                std::fs::read(dst.join("sub/deep/b.tar.gz")).unwrap().len(),
                4096
            );

            // Mover + desfazer.
            transfer(&[f(&src.join("a.txt"))], &f(&dst), Transfer::Move, noop())
                .await
                .unwrap();
            assert!(dst.join("a.txt").exists() && !src.join("a.txt").exists());
            undo(noop()).await.unwrap();
            assert!(src.join("a.txt").exists() && !dst.join("a.txt").exists());

            // Mover uma pasta para dentro dela mesma é ignorado.
            let out = transfer(
                &[f(&src.join("sub"))],
                &f(&src.join("sub/deep")),
                Transfer::Move,
                noop(),
            )
            .await
            .unwrap();
            assert!(out.is_empty() && src.join("sub/deep").exists());
            // Copiar também (senão a cópia recursaria para sempre).
            let out = transfer(
                &[f(&src.join("sub"))],
                &f(&src.join("sub/deep")),
                Transfer::Copy,
                noop(),
            )
            .await
            .unwrap();
            assert!(out.is_empty() && !src.join("sub/deep/sub").exists());

            // Renomear + desfazer.
            let to = rename(&f(&src.join("a.txt")), "novo.txt").await.unwrap();
            assert_eq!(to.path().unwrap(), src.join("novo.txt"));
            undo(noop()).await.unwrap();
            assert!(src.join("a.txt").exists());

            // Nova pasta numera quando já existe.
            let n1 = new_folder(&f(&root)).await.unwrap();
            let n2 = new_folder(&f(&root)).await.unwrap();
            assert_eq!(n1.basename().unwrap(), std::path::Path::new("Nova pasta"));
            assert_eq!(n2.basename().unwrap(), std::path::Path::new("Nova pasta 2"));

            // Apagar de vez é recursivo.
            delete(&[f(&dst.join("sub"))]).await.unwrap();
            assert!(!dst.join("sub").exists());
        });
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn trash_and_restore() {
        // Usa a lixeira real do usuário; o arquivo volta no fim.
        let root = glib::home_dir().join(format!(".burrow-trash-test-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("lixo.txt");
        std::fs::write(&file, "x").unwrap();
        run(async {
            let n = trash(&[gio::File::for_path(&file)]).await.unwrap();
            assert_eq!(n, 1);
            assert!(!file.exists());
            match undo(noop()).await.unwrap() {
                Some(Undone::Restored(v)) => assert_eq!(v.len(), 1),
                _ => panic!("esperava restauração"),
            }
        });
        assert!(file.exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
