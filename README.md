uni# Burrow

*[Leia em português](README.pt-BR.md)*

A fast, native file manager for Linux, inspired by the macOS Finder, written in **Rust + GTK4**.
Animations are built from springs and touch only transform and opacity. The interface is in
English or Brazilian Portuguese.

![Burrow — icon grid, light theme](docs/screenshots/icons-light.png)

| Columns + info panel (dark) | Quick Look |
|---|---|
| ![Columns view](docs/screenshots/columns-dark.png) | ![Quick Look preview](docs/screenshots/preview-light.png) |
| **List view (Meia-noite theme)** | **Context menu** |
| ![List view](docs/screenshots/theme-meia-noite.png) | ![Context menu](docs/screenshots/context-menu.png) |
| **Floresta theme** | **Areia theme** |
| ![Floresta theme](docs/screenshots/theme-floresta.png) | ![Areia theme](docs/screenshots/theme-areia.png) |

## Features

- **Four views.**
  - **Icons:** lasso selection with "marching ants"; `Ctrl+scroll` resizes icons from 75% to 250%.
  - **List:** zebra rows, sortable columns.
  - **Columns:** Finder-style, with an info panel showing permissions, owner and tags.
  - **Quick Look** (`Space`): text, Markdown and images.
- **File operations:** copy and move with progress, rename, trash, permanent delete (with
  confirmation) and undo. Drag and drop works between folders and with other apps, and
  folders spring open after 700 ms. Also cut/copy/paste, and a folder monitor that applies
  changes as diffs to the model.
- **Freedesktop thumbnails:** existing ones in `~/.cache/thumbnails` are read first; images are
  generated on demand, only for visible items, and cancelled when they scroll away.
- **Tags** stored in the `user.xdg.tags` extended attribute (JSON fallback when xattrs are
  unsupported), shown as dots and filterable from the sidebar.
- **Search:** instant filtering of the current folder; `Enter` runs a recursive search in the background.
- **Themes:** six built-in themes plus your own `.theme` files, hot-reloaded on save. The
  System theme follows the system light/dark preference (GTK theme name + portal `color-scheme`).
- **Language:** follows the system (Portuguese on a Portuguese system, English otherwise);
  **⋯ → Language** switches it and reopens Burrow in the same folder, so GTK dialogs and file
  kinds follow too.
- **Font:** **⋯ → Font** picks any installed font family (or the system font) and a text size
  from Pequeno to Muito grande.
- **13 small animations:**
  - folders that "breathe" on hover;
  - staggered entrance when opening a folder;
  - FLIP transition between views;
  - files flying in an arc to a trash that chomps;
  - shredded paper on permanent delete;
  - confetti when tagging;
  - airport-board letter flip on rename;
  - a Konami-code easter egg;
  - and more.

  All of them can be interrupted, and they turn off when `gtk-enable-animations` is false.

## Install

Requires GTK 4.14+ and libadwaita 1.5+ (Linux Mint 22, Ubuntu 24.04 or newer). Works on X11 and Wayland.

```bash
sudo apt install build-essential libgtk-4-dev libadwaita-1-dev
git clone https://github.com/berdfandrade/burrow.git && cd burrow
./install.sh              # builds and installs binary, .desktop entry and icon into ~/.local
```

### Uninstall

Just type on the same script:
```bash
./install.sh --uninstall
```

Or just run it:

```bash
cargo run --release -- ~/Downloads
```

## Shortcuts

| Key | Action |
|---|---|
| `Space` | Quick Look (← → to browse) |
| `Enter` / `F2` | rename |
| `Ctrl+O`, double-click | open |
| `Alt+←` `Alt+→` `Alt+↑` | back / forward / parent folder |
| `Ctrl+1..3`, `Ctrl+4` | icons, list, columns; Quick Look |
| `Ctrl+scroll`, `Ctrl++` `Ctrl+-` `Ctrl+0` | icon size |
| `Ctrl+Shift+N` | new folder |
| `Delete` / `Shift+Delete` | move to trash / delete permanently |
| `Ctrl+C` `Ctrl+X` `Ctrl+V` | copy, cut, paste |
| `Ctrl+Z` | undo |
| `Ctrl+F` / `Ctrl+L` / `Ctrl+H` | search / type a path / hidden files |
| `F4` | open a terminal here |
| letters | jump to item |

## Themes

**⋯ → Theme** lists the built-ins:

| Theme | Look |
|---|---|
| System | follows the system light/dark preference |
| Light | white |
| Dark | graphite |
| Sand | warm beige |
| Forest | green |
| Midnight | deep blue |

Your own themes appear in the same menu. **Theme → Themes Folder…** opens
`~/.config/burrow/themes/` with an example. A theme is a short key = value file:

```ini
name = Oceano
base = escuro          # claro | escuro | auto
accent = #3fb6c9
win = #0f1b24
side = #0b151c
folder_back = #2e8fb0
folder_front = #5ab6d4
```

Missing tokens come from the base theme. Every color is validated and re-serialized before it
reaches the CSS, and invalid lines are reported on the terminal. Burrow also styles menus,
tooltips, entries and dialogs itself, so GTK themes that rely on CSS variables (unsupported in
GTK 4.14) don't leave them transparent.

## Performance

Measured on Linux Mint 22.3 (Cinnamon, X11), GTK 4.14.5 and a GTX 1060 (NVIDIA driver), with a
release build. `examples/baseline.rs` is an empty GTK4 window on the same machine.

| Metric | Burrow | Empty GTK4 window |
|---|---|---|
| First frame after launch (warm cache) | **~185 ms** idle | 85 ms |
| Folder with 10,000 files: first items | **6–30 ms** | — |
| Folder with 10,000 files: full listing | **~0.4 s** icons, ~0.35 s list, ~0.26 s columns | — |
| Memory, home folder open | 166 MB RSS / **74 MB private** | 129 MB RSS / 42 MB private |
| Release binary | 1.0 MB | — |

What made the difference:

- **Lazy tooltips.** `set_tooltip_text` on every recycled cell was doing a synchronous X server
  round-trip, which took the 10,000-file listing to 8.8 s. It now takes 0.4 s.
- **No `adw::init()`.** It cost ~280 ms at startup. libadwaita is used only for `SpringAnimation`.
- **Only the visible view is attached to the model**, and the `Stack` is not homogeneous.
  Measuring a hidden `GridView` instantiated one widget per file.
- **Native GTK sorters** (`StringSorter` with filename collation, `NumericSorter`), whose sort
  keys are computed once per item instead of calling Rust on every comparison.
- **Coalesced inserts:** the first batch is shown immediately, then at most one model update every 100 ms.

Reproduce with:

```bash
BURROW_PERF=exit target/release/burrow
BURROW_PERF=exit BURROW_PERF_NAV=/big/folder target/release/burrow
```

## Architecture

```
src/
  main.rs            app setup (no adw::init)
  window.rs          window, header, navigation, shortcuts, file-operation animations
  theme.rs           themes, generated CSS, light/dark detection
  model/             FileItem (GObject), async Directory listing + monitor, native sorters, thumbnails
  views/             icon grid, list, columns + info panel, Quick Look
  widgets/           FileTile (custom snapshot, item animations), sidebar, path bar, empty states, progress
  anim/              interruptible spring channels, particle and flight layer
  ops/               copy/move/rename/trash/undo, tags
```

The approved design mockups are in [`design/`](design/), and the full spec is in [`CLAUDE.md`](CLAUDE.md).

## Known limitations

- PDF preview shows the cached thumbnail when one exists; it does not render the first page.
- Video and PDF thumbnails appear only if another program already generated them.
- By default Burrow uses the system UI font; any installed font can be picked in **⋯ → Font**.

## License

[MIT](LICENSE)
