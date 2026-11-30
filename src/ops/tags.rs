//! Etiquetas no atributo estendido `user.xdg.tags` (o mesmo que outros
//! gerenciadores usam). Onde o sistema de arquivos não suporta xattr, cai num
//! JSON simples em `~/.local/share/burrow/tags.json` (`{"uri": "tags"}`).

use crate::model::FileItem;
use crate::theme;
use gtk::{gio, glib, prelude::*};
use std::cell::RefCell;
use std::collections::HashMap;

thread_local! {
    static FALLBACK: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}

fn store_file() -> gio::File {
    gio::File::for_path(glib::user_data_dir().join("burrow").join("tags.json"))
}

/// Carrega o JSON de reserva em background.
pub fn init() {
    glib::spawn_future_local(async {
        if let Ok((bytes, _)) = store_file().load_contents_future().await {
            let map = parse(&String::from_utf8_lossy(&bytes));
            FALLBACK.with(|f| f.borrow_mut().extend(map));
        }
    });
}

pub fn apply_fallback(item: &FileItem) {
    if !item.tags_raw().is_empty() {
        return;
    }
    let found = FALLBACK.with(|f| {
        let f = f.borrow();
        if f.is_empty() {
            None
        } else {
            f.get(item.file().uri().as_str()).cloned()
        }
    });
    if let Some(raw) = found {
        item.set_tags_raw(raw);
    }
}

/// Define a etiqueta (0 = nenhuma) preservando etiquetas de outros apps.
pub async fn set_tag(item: &FileItem, tag: u8) -> Result<(), glib::Error> {
    let mut parts: Vec<String> = item
        .tags_raw()
        .split(',')
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty() && !theme::TAGS.iter().any(|(n, _)| n.eq_ignore_ascii_case(s)))
        .collect();
    if let Some((name, _)) = (tag as usize)
        .checked_sub(1)
        .and_then(|i| theme::TAGS.get(i))
    {
        parts.insert(0, (*name).to_owned());
    }
    let raw = parts.join(",");
    let file = item.file().clone();
    let info = gio::FileInfo::new();
    info.set_attribute_string("xattr::xdg.tags", &raw);
    let res = file
        .set_attributes_future(
            &info,
            gio::FileQueryInfoFlags::NONE,
            glib::Priority::DEFAULT,
        )
        .await;
    if res.is_err() {
        // Sem xattr: guarda no JSON.
        let uri = file.uri().to_string();
        let json = FALLBACK.with(|f| {
            let mut f = f.borrow_mut();
            if raw.is_empty() {
                f.remove(&uri);
            } else {
                f.insert(uri, raw.clone());
            }
            serialize(&f)
        });
        let out = store_file();
        if let Some(dir) = out.parent() {
            let _ = dir.make_directory_future(glib::Priority::DEFAULT).await;
        }
        out.replace_contents_future(
            json.into_bytes(),
            None,
            false,
            gio::FileCreateFlags::REPLACE_DESTINATION,
        )
        .await
        .map_err(|(_, e)| e)?;
    }
    item.set_tags_raw(raw);
    item.notify_changed();
    Ok(())
}

fn escape(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn serialize(map: &HashMap<String, String>) -> String {
    let mut out = String::from("{\n");
    for (i, (k, v)) in map.iter().enumerate() {
        out.push_str("  ");
        escape(k, &mut out);
        out.push_str(": ");
        escape(v, &mut out);
        out.push_str(if i + 1 < map.len() { ",\n" } else { "\n" });
    }
    out.push('}');
    out
}

/// Lê um objeto JSON plano de strings. Entradas inválidas são ignoradas.
fn parse(text: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut chars = text.chars().peekable();
    let mut strings = Vec::new();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut s = String::new();
        while let Some(c) = chars.next() {
            match c {
                '"' => break,
                '\\' => match chars.next() {
                    Some('n') => s.push('\n'),
                    Some('t') => s.push('\t'),
                    Some('u') => {
                        let hex: String = chars.by_ref().take(4).collect();
                        if let Some(ch) =
                            u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32)
                        {
                            s.push(ch);
                        }
                    }
                    Some(o) => s.push(o),
                    None => break,
                },
                c => s.push(c),
            }
        }
        strings.push(s);
        if strings.len() == 2 {
            let v = strings.pop().unwrap_or_default();
            let k = strings.pop().unwrap_or_default();
            map.insert(k, v);
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_roundtrip() {
        let mut m = HashMap::new();
        m.insert(
            "file:///tmp/a \"b\".txt".to_string(),
            "Trabalho,x\\y".to_string(),
        );
        m.insert("file:///tmp/ç".to_string(), "Ideias".to_string());
        assert_eq!(parse(&serialize(&m)), m);
    }
}
