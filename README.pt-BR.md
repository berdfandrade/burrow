# Burrow

*[Read in English](README.md)*

![Burrow — grade de ícones](docs/screenshots/icons-light.png)

Navegador de arquivos nativo para Linux, inspirado no Finder, em **Rust + GTK4**.
A libadwaita é usada só pelas animações de mola (sem `adw::init()` e sem o visual Adwaita).
O design aprovado está em `design/`, e as regras do projeto, em `CLAUDE.md`.

## Telas

| Colunas + painel de informações | Prévia rápida |
|---|---|
| ![Colunas](docs/screenshots/columns-dark.png) | ![Prévia](docs/screenshots/preview-light.png) |

Mais telas em [`docs/screenshots/`](docs/screenshots/).

## Rodar

```bash
sudo apt install build-essential libgtk-4-dev libadwaita-1-dev
cargo run --release            # abre a pasta pessoal
cargo run --release -- ~/Downloads
```

Para instalar no menu de aplicativos (sem sudo, em `~/.local`):

```bash
./install.sh              # compila, instala binário, .desktop e ícone
./install.sh --uninstall
```

Compatível com GTK 4.14 / libadwaita 1.5 (Linux Mint 22, Ubuntu 24.04). X11 e Wayland.

## O que tem

- Janela com decoração própria (botões à direita), barra lateral (Favoritos, Locais com
  volumes montados, Etiquetas), barra de caminho clicável (`Ctrl+L` para digitar) e barra de status.
- Visualizações **Ícones** (laço com "formiguinhas"; `Ctrl+scroll` ou `Ctrl++`/`Ctrl+-` mudam o tamanho de 75% a 250%), **Lista** (zebrada, ordenável pelos
  cabeçalhos), **Colunas** (encadeadas + painel de informações) e **Prévia rápida**
  (texto, markdown e imagens).
- Copiar/mover com progresso, renomear, lixeira, apagar de vez (com confirmação),
  desfazer, arrastar e soltar (inclusive de/para outros apps), pastas com "mola" (700 ms),
  copiar/recortar/colar, monitor da pasta com diferenças aplicadas no modelo.
- Miniaturas freedesktop (lê `~/.cache/thumbnails` antes de gerar; só itens visíveis).
- Etiquetas em `user.xdg.tags` (reserva em `~/.local/share/burrow/tags.json`).
- Busca instantânea na pasta; `Enter` faz a busca recursiva em background.
- Tema claro/escuro do sistema (nome do tema GTK + portal `color-scheme`) e 4 cores de destaque.
- **⋯ → Idioma**: português ou inglês. Por padrão segue o sistema (português num sistema
  em português, inglês nos outros); ao trocar, o Burrow reabre na mesma pasta, para os
  diálogos do GTK e os tipos de arquivo acompanharem.
- **⋯ → Fonte**: qualquer família instalada (ou a do sistema) e o tamanho do texto, de
  Pequeno a Muito grande.
- As 14 animações do `CLAUDE.md`, só com transform/opacidade, interrompíveis e
  desligadas quando `gtk-enable-animations = false`.

## Temas

Menu **⋯ → Tema**: *Sistema* (segue claro/escuro do sistema), *Claro*, *Escuro*, *Areia*,
*Floresta*, *Meia-noite* e os seus temas. **Tema → Pasta de temas…** abre
`~/.config/burrow/themes/` com um exemplo (`oceano.theme`). Os arquivos são recarregados ao salvar.

```ini
name = Oceano
base = escuro        # claro | escuro | auto
accent = #3fb6c9     # cor de destaque sugerida
win = #0f1b24        # qualquer token: win side side_border text sub div hover zebra
folder_back = #2e8fb0 # seg seg_on seg_fg field footer footer_div path path_sep icon
                     # icon_dim tb_hover side_sel side_hover col_path btn btn_border code
                     # card card_head menu menu_border tile_sel page_bg page_border
                     # page_line folder_back folder_front
```

Tokens que faltam vêm da base. Cores inválidas são ignoradas, com aviso no terminal.
Menus, dicas, campos de texto e diálogos usam as cores do tema do Burrow, mesmo que o
tema GTK do sistema use variáveis CSS que o GTK 4.14 não suporta.

## Atalhos

| Tecla | Ação |
|---|---|
| `Espaço` | prévia rápida (← → navegam) |
| `Enter` / `F2` | renomear |
| `Ctrl+O`, duplo clique | abrir |
| `Alt+←` `Alt+→` `Alt+↑` | voltar / avançar / pasta pai |
| `Ctrl+1..3`, `Ctrl+4` | ícones, lista, colunas; prévia |
| `Ctrl+scroll`, `Ctrl++` `Ctrl+-` `Ctrl+0` | tamanho dos ícones |
| `Ctrl+Shift+N` | nova pasta |
| `Delete` / `Shift+Delete` | lixeira / apagar de vez |
| `Ctrl+C` `Ctrl+X` `Ctrl+V` | copiar, recortar, colar |
| `Ctrl+Z` | desfazer |
| `Ctrl+F` / `Ctrl+L` / `Ctrl+H` | busca / digitar caminho / ocultos |
| `F4` | abrir terminal aqui |
| letras | ir ao item |

## Desempenho medido

Medido em 30/11/2026 num Linux Mint 22.3 (Cinnamon, X11) com GTK 4.14.5 e GeForce GTX 1060
(driver NVIDIA), build release. A linha de base `examples/baseline.rs` é uma janela GTK4 vazia
na mesma máquina. Para reproduzir:

```bash
BURROW_PERF=exit target/release/burrow                          # 1º quadro + listagem
BURROW_PERF=exit BURROW_PERF_NAV=/pasta/grande target/release/burrow   # abrir pasta "a quente"
```

| Métrica | Meta | Burrow | Janela GTK4 vazia |
|---|---|---|---|
| 1º quadro após lançar (cache quente) | < 200 ms | **~185 ms** com a máquina ociosa (~270 ms com load 3,8) | 85 ms (~150 ms com load 3,8) |
| Abrir pasta com 10.000 arquivos, primeiros itens | < 50 ms | **6–30 ms** | — |
| 10.000 arquivos, listagem completa sem travar | — | **~0,4 s** ícones, ~0,35 s lista, ~0,26 s colunas | — |
| Memória com a pasta pessoal aberta | < 60 MB RSS | 166 MB RSS / **74 MB privada** | 129 MB RSS / 42 MB privada |
| Binário release | — | 1,0 MB | — |

**A meta de RSS não é atingível nesta máquina.** Uma janela GTK4 vazia já ocupa ~129 MB de
RSS (bibliotecas compartilhadas do GTK e do driver NVIDIA). O custo próprio do Burrow é
de ~32 MB de memória privada acima dessa base, e ~52 MB com 10.000 arquivos abertos.

### Correções que fizeram diferença

- **Tooltip sob demanda:** `set_tooltip_text` no bind consultava o ponteiro no servidor X a cada
  item reciclado. Isso levava a listagem de 10k arquivos a 8,8 s; agora leva 0,4 s.
- **Sem `adw::init()`:** custava ~280 ms de partida.
- **`Stack` não homogêneo e só a visualização visível ligada ao modelo:** medir um `GridView`
  oculto instanciava um widget por arquivo.
- **Sorters nativos (`StringSorter`/`NumericSorter`) com chaves pré-calculadas**, no lugar
  de closures chamadas a cada comparação.
- **Inserções agrupadas:** primeiro lote imediato, depois no máximo a cada 100 ms.

## Diagnóstico

`BURROW_SHOT=saida.png` renderiza a janela pelo GSK e fecha (`BURROW_SHOT_VIEW=list|columns|preview`).
`BURROW_COLOR_SCHEME=light|dark` força claro/escuro e `BURROW_THEME=<id>` força um tema, sem gravar no config.
No modo de diagnóstico, o app roda como instância separada, mesmo com outro Burrow aberto.

## Limitações conhecidas

- A prévia de PDF mostra a miniatura do cache, quando existe (não renderiza a 1ª página).
- Miniaturas de vídeo/PDF só aparecem se outro programa já as gerou no cache.
- Por padrão o app usa a fonte da interface do sistema: pedir Inter quando ela não está
  instalada fazia o fontconfig reordenar 700+ fontes a cada tamanho. Outra fonte instalada
  pode ser escolhida em **⋯ → Fonte**.
