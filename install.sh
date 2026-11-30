#!/bin/sh
# Instala o Burrow para o usuário atual (sem sudo):
#   binário  -> ~/.local/bin/burrow
#   atalho   -> ~/.local/share/applications/io.github.Burrow.desktop
#   ícone    -> ~/.local/share/icons/hicolor/scalable/apps/io.github.Burrow.svg
# Uso: ./install.sh            (instala)
#      ./install.sh --uninstall
set -eu
cd "$(dirname "$0")"
PREFIX="${PREFIX:-$HOME/.local}"
BIN="$PREFIX/bin/burrow"
APPS="$PREFIX/share/applications"
ICONS="$PREFIX/share/icons/hicolor"
DESKTOP="$APPS/io.github.Burrow.desktop"
ICON="$ICONS/scalable/apps/io.github.Burrow.svg"

refresh() {
    command -v update-desktop-database >/dev/null && update-desktop-database -q "$APPS" || true
    command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -t -f "$ICONS" || true
}

if [ "${1:-}" = "--uninstall" ]; then
    rm -f "$BIN" "$DESKTOP" "$ICON"
    refresh
    echo "Burrow removido."
    exit 0
fi

cargo build --release
install -Dm755 target/release/burrow "$BIN"
install -Dm644 data/io.github.Burrow.svg "$ICON"
mkdir -p "$APPS"
# Exec com caminho absoluto: funciona mesmo se ~/.local/bin não estiver no PATH do menu.
sed "s|^Exec=burrow|Exec=$BIN|" data/io.github.Burrow.desktop > "$DESKTOP"
chmod 644 "$DESKTOP"
refresh
echo "Burrow instalado: procure \"Burrow\" no menu de aplicativos."
# O app é de instância única: uma janela antiga aberta continua com o
# binário anterior, e abrir o atalho só a traz de volta.
if pgrep -x burrow >/dev/null 2>&1; then
    echo "Atenção: há um Burrow aberto com a versão anterior. Feche todas as janelas dele e abra de novo."
fi
