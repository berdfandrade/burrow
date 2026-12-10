//! Idioma da interface: português (o texto-fonte) ou inglês.
//!
//! `tr("Nova pasta")` devolve o texto no idioma ativo; `trf` substitui cada
//! `{}` pelos argumentos, em ordem. A chave é sempre o português; um teste
//! garante que todo texto passado a `tr`/`trf` no código tem tradução.
//!
//! O idioma é decidido uma vez, na partida: o de `⋯ → Idioma`, ou o do
//! sistema (português se o sistema estiver em português, senão inglês).
//! Quando a escolha difere do sistema, `LANGUAGE` é ajustado antes do GTK
//! iniciar, para os textos do sistema (tipos de arquivo, diálogos do GTK,
//! nomes de aplicativos) acompanharem.

use crate::config;
use std::cell::Cell;
use std::fmt::Display;

thread_local! {
    static EN: Cell<bool> = const { Cell::new(false) };
}

/// Idiomas oferecidos no menu (id, nome no próprio idioma).
pub const LANGS: [(&str, &str); 2] = [("pt", "Português"), ("en", "English")];

fn system_is_pt() -> bool {
    gtk::glib::language_names()
        .first()
        .is_some_and(|l| l.starts_with("pt"))
}

/// Chamar no começo de `main`, antes de criar threads ou iniciar o GTK.
pub fn init() {
    let sys_pt = system_is_pt();
    let en = match config::get().lang.as_str() {
        "en" => true,
        "pt" => false,
        _ => !sys_pt,
    };
    EN.with(|e| e.set(en));
    if en == sys_pt {
        // Ainda sem threads: mudar o ambiente aqui é seguro.
        std::env::set_var("LANGUAGE", if en { "en" } else { "pt_BR:pt" });
    }
}

pub fn is_en() -> bool {
    EN.with(Cell::get)
}

/// Texto no idioma ativo.
pub fn tr(pt: &str) -> &str {
    if is_en() {
        en(pt).unwrap_or(pt)
    } else {
        pt
    }
}

/// Como `tr`, substituindo cada `{}` por um argumento, em ordem.
pub fn trf(pt: &str, args: &[&dyn Display]) -> String {
    let mut out = String::new();
    let mut args = args.iter();
    let mut parts = tr(pt).split("{}").peekable();
    while let Some(p) = parts.next() {
        out.push_str(p);
        if parts.peek().is_some() {
            if let Some(a) = args.next() {
                out.push_str(&a.to_string());
            }
        }
    }
    out
}

/// Nomes de volume chegam já traduzidos pelo monitor de volumes do sistema
/// (outro processo, no idioma do sistema): "Volume de 239 GB" ⇄ "239 GB Volume".
pub fn volume_name(name: &str) -> String {
    if is_en() {
        if let Some(size) = name.strip_prefix("Volume de ") {
            return format!("{size} Volume");
        }
    } else if let Some(size) = name.strip_suffix(" Volume") {
        return format!("Volume de {size}");
    }
    name.to_owned()
}

fn en(pt: &str) -> Option<&'static str> {
    Some(match pt {
        // Barra lateral
        "Favoritos" => "Favorites",
        "Recentes" => "Recent",
        "Área de trabalho" => "Desktop",
        "Documentos" => "Documents",
        "Downloads" => "Downloads",
        "Imagens" => "Pictures",
        "Projetos" => "Projects",
        "Locais" => "Places",
        "Sistema de arquivos" => "File System",
        "Rede" => "Network",
        "Lixeira" => "Trash",
        "Etiquetas" => "Tags",
        // Etiquetas
        "Trabalho" => "Work",
        "Pessoal" => "Personal",
        "Importante" => "Important",
        "Ideias" => "Ideas",
        "Nenhuma" => "None",
        // Cabeçalho
        "Voltar (Alt+←)" => "Back (Alt+←)",
        "Avançar (Alt+→)" => "Forward (Alt+→)",
        "Ícones (Ctrl+1)" => "Icons (Ctrl+1)",
        "Lista (Ctrl+2)" => "List (Ctrl+2)",
        "Colunas (Ctrl+3)" => "Columns (Ctrl+3)",
        "Prévia rápida (Espaço)" => "Quick Look (Space)",
        "Nova pasta (Ctrl+Shift+N)" => "New Folder (Ctrl+Shift+N)",
        "Mais ações" => "More Actions",
        "Minimizar" => "Minimize",
        "Maximizar" => "Maximize",
        "Fechar" => "Close",
        "Buscar" => "Search",
        "Buscar (Ctrl+F)" => "Search (Ctrl+F)",
        "Buscar em {}" => "Search {}",
        // Menus
        "Abrir" => "Open",
        "Abrir com" => "Open With",
        "Abrir com {}" => "Open with {}",
        "Abrir com…" => "Open With…",
        "Prévia rápida" => "Quick Look",
        "Renomear…" => "Rename…",
        "Copiar" => "Copy",
        "Recortar" => "Cut",
        "Colar" => "Paste",
        "Etiqueta" => "Tag",
        "Mover para a lixeira" => "Move to Trash",
        "Apagar permanentemente…" => "Delete Permanently…",
        "Abrir terminal aqui" => "Open Terminal Here",
        "Nova pasta" => "New Folder",
        "Mostrar arquivos ocultos" => "Show Hidden Files",
        "Mostrar arquivos ocultos (Ctrl+H)" => "Show Hidden Files (Ctrl+H)",
        "Desfazer" => "Undo",
        "Cor de destaque" => "Accent Color",
        "Azul" => "Blue",
        "Laranja" => "Orange",
        "Verde" => "Green",
        "Roxo" => "Purple",
        "Tema" => "Theme",
        "Meus temas" => "My Themes",
        "Pasta de temas…" => "Themes Folder…",
        "Sistema" => "System",
        "Claro" => "Light",
        "Escuro" => "Dark",
        "Areia" => "Sand",
        "Floresta" => "Forest",
        "Meia-noite" => "Midnight",
        "Fonte" => "Font",
        "Fonte do sistema" => "System Font",
        "Escolher fonte…" => "Choose Font…",
        "Fonte do Burrow" => "Burrow Font",
        "Tamanho do texto" => "Text Size",
        "Pequeno" => "Small",
        "Normal" => "Normal",
        "Grande" => "Large",
        "Muito grande" => "Extra Large",
        "Idioma" => "Language",
        "Idioma do sistema" => "System Language",
        "Nenhum aplicativo encontrado" => "No applications found",
        // Barra de status e mensagens
        "item" => "item",
        "itens" => "items",
        "{} {}" => "{} {}",
        "{} de {} {} selecionado" => "{} of {} {} selected",
        "{} de {} {} selecionados" => "{} of {} {} selected",
        " · {} disponíveis" => " · {} available",
        "Ícones em {}%" => "Icons at {}%",
        "Mostrando arquivos ocultos" => "Showing hidden files",
        "Ocultando arquivos ocultos" => "Hiding hidden files",
        "Erro ao abrir: {}" => "Could not open: {}",
        "Não foi possível abrir: {}" => "Could not open: {}",
        "Não foi possível montar o volume" => "Could not mount the volume",
        "O terminal só abre em pastas locais" => "The terminal only opens in local folders",
        "Nenhum terminal encontrado (x-terminal-emulator, gnome-terminal ou $TERMINAL)" => {
            "No terminal found (x-terminal-emulator, gnome-terminal or $TERMINAL)"
        }
        "Edite ou copie um .theme aqui — o Burrow recarrega ao salvar" => {
            "Edit or copy a .theme file here — Burrow reloads it on save"
        }
        "Falha ao transferir: {}" => "Transfer failed: {}",
        "{} copiado(s) para a área de transferência" => "{} copied to the clipboard",
        "{} recortado(s) para a área de transferência" => "{} cut to the clipboard",
        "Não foi possível mover para a lixeira: {}" => "Could not move to the trash: {}",
        "Apagar “{}” permanentemente?" => "Delete “{}” permanently?",
        "Apagar {} itens permanentemente?" => "Delete {} items permanently?",
        "Esta ação não pode ser desfeita." => "This cannot be undone.",
        "Cancelar" => "Cancel",
        "Apagar" => "Delete",
        "Erro ao apagar: {}" => "Could not delete: {}",
        "Nada para desfazer" => "Nothing to undo",
        "{} item(ns) de volta da lixeira" => "{} item(s) restored from the trash",
        "Não foi possível desfazer: {}" => "Could not undo: {}",
        "Não foi possível criar a pasta: {}" => "Could not create the folder: {}",
        "Não foi possível renomear: {}" => "Could not rename: {}",
        "Não foi possível etiquetar: {}" => "Could not tag: {}",
        "Renomeação desfeita" => "Rename undone",
        "Movimentação desfeita" => "Move undone",
        "Cópia desfeita (cópias na lixeira)" => "Copy undone (copies moved to the trash)",
        "Nova pasta desfeita" => "New folder undone",
        "cópia" => "copy",
        // Visualizações
        "Nome" => "Name",
        "Modificado" => "Modified",
        "Tamanho" => "Size",
        "Tipo" => "Kind",
        "Criado" => "Created",
        "Permissões" => "Permissions",
        "Dono" => "Owner",
        "Pasta" => "Folder",
        "Documento" => "Document",
        "Hoje, {}" => "Today, {}",
        "Ontem, {}" => "Yesterday, {}",
        // Prévia rápida
        "Fechar prévia (Espaço)" => "Close Quick Look (Space)",
        "Tela cheia" => "Full Screen",
        "Sem prévia para este tipo de arquivo" => "No preview for this kind of file",
        "{}{} · ← → para navegar, espaço para fechar" => {
            "{}{} · ← → to browse, Space to close"
        }
        // Estados vazios
        "Sem permissão para abrir esta pasta" => "No permission to open this folder",
        "Nada por aqui… ainda" => "Nothing here… yet",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Todo literal passado a `tr(`/`trf(` em `src/` precisa de tradução.
    #[test]
    fn every_string_has_english() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
        let mut missing = Vec::new();
        let mut stack = vec![std::path::PathBuf::from(dir)];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                if p.extension().is_none_or(|x| x != "rs") {
                    continue;
                }
                let src = std::fs::read_to_string(&p).unwrap();
                for call in ["tr(\"", "trf(\""] {
                    let mut rest = src.as_str();
                    while let Some(i) = rest.find(call) {
                        // Ignora `ptr(`, `attr(` etc.
                        let prev = rest[..i].chars().last();
                        rest = &rest[i + call.len()..];
                        if prev.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                            continue;
                        }
                        let end = rest.find('"').unwrap();
                        let s = rest[..end].replace("\\\"", "\"");
                        if en(&s).is_none() {
                            missing.push(format!("{}: {s}", p.display()));
                        }
                    }
                }
            }
        }
        assert!(missing.is_empty(), "sem tradução:\n{}", missing.join("\n"));
    }

    #[test]
    fn volume_names() {
        assert_eq!(volume_name("Volume de 239 GB"), "Volume de 239 GB");
        assert_eq!(volume_name("239 GB Volume"), "Volume de 239 GB");
        EN.with(|e| e.set(true));
        assert_eq!(volume_name("Volume de 239 GB"), "239 GB Volume");
        EN.with(|e| e.set(false));
    }

    #[test]
    fn trf_fills_in_order() {
        assert_eq!(
            trf("{} de {} {} selecionados", &[&2, &5, &"itens"]),
            "2 de 5 itens selecionados"
        );
    }
}
