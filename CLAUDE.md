# Burrow — navegador de arquivos para Linux

Navegador de arquivos nativo para Linux, fortemente inspirado no Finder do macOS,
com animações criativas e divertidas. Prioridades, nesta ordem:
**leveza → desempenho → fidelidade ao design → diversão nas animações.**

O design aprovado está em `design/` (3 telas em HTML de referência — leia as cores,
tamanhos, espaçamentos e estrutura direto do markup; os `{{...}}` são templates,
os dados de exemplo estão no `renderVals()` de cada arquivo):

- `design/Main.dc.html` — janela principal, tema claro, visualizações ícones e lista
- `design/Colunas.dc.html` — visualização em colunas, tema escuro, painel de informações
- `design/Previa.dc.html` — prévia rápida (barra de espaço)

O ambiente do usuário é Linux com Cinnamon (X11), mas o app deve funcionar também em Wayland.

---

## Stack (decidida — não trocar sem perguntar)

- **Rust** (edição 2021, stable) + **GTK4** via `gtk4-rs` (use a versão estável mais recente no crates.io).
- **libadwaita** (`libadwaita` crate) **somente** pelas animações (`adw::SpringAnimation`,
  `adw::TimedAnimation`, `adw::CallbackAnimationTarget`). Não use `adw::ApplicationWindow`
  nem o visual Adwaita: a janela é `gtk::ApplicationWindow` com CSS próprio. Se `adw::init()`
  carregar estilos indesejados, neutralize-os no CSS do app.
- **GIO** para tudo de arquivos: `gio::File::enumerate_children_future`, `gio::FileMonitor`,
  `gio::AppInfo` (Abrir com…), `gio::File::trash_future`, copiar/mover com progresso.
- Nada de WebView, Electron, Tauri ou runtime JS.
- Dependências mínimas. Cada crate a mais precisa de justificativa no commit.

Por quê: GTK4 renderiza pela GPU (GSK/NGL ou Vulkan), as views com modelo (`GridView`,
`ListView`, `ColumnView`) são virtualizadas e reciclam widgets, e o binário fica pequeno,
sem um motor de navegador.

---

## Metas de desempenho (critérios de aceitação)

| Métrica | Meta |
|---|---|
| Janela visível após o lançamento (a frio) | < 200 ms |
| Memória com a pasta pessoal aberta | < 60 MB RSS |
| Abrir pasta com 10.000 arquivos | primeiros itens em < 50 ms, lista completa sem travar a UI |
| Rolagem e animações | 60 fps estáveis (testar com `GSK_DEBUG=fps` / GTK Inspector) |
| Binário release | `opt-level=3`, `lto="fat"`, `codegen-units=1`, `strip=true`, `panic="abort"` |

Regras que garantem isso:

1. **Nunca** fazer I/O na thread principal. Listagem assíncrona em lotes (ex.: 200 itens)
   e inserção incremental no `gio::ListStore`.
2. Views sempre com modelo + `SignalListItemFactory` (virtualizadas). Nada de criar um widget por arquivo à mão.
3. Miniaturas: carregar sob demanda só para itens visíveis, em background, seguindo a
   especificação freedesktop (`~/.cache/thumbnails/normal|large`, nome = MD5 da URI).
   Ler as miniaturas existentes antes de gerar novas. Cancelar o que sair da tela.
4. Ícones de tipo de arquivo desenhados uma vez e cacheados como `gdk::Texture`/`gsk::RenderNode`.
5. **Animações só com transform e opacidade** (`gtk::Snapshot::translate/scale/rotate`,
   `push_opacity`) dentro de um `snapshot()` customizado. Nunca animar largura, altura ou
   margem — isso força relayout a cada quadro.
6. Respeitar `gtk-enable-animations = false` (Configurações do sistema): todas as
   animações viram transições instantâneas ou fades de 100 ms.
7. `gio::FileMonitor` na pasta atual; aplicar as mudanças como diferenças no modelo (com animação), sem recarregar tudo.

---

## Arquitetura sugerida

```
src/
  main.rs            # gtk::Application, CSS, atalhos
  window.rs          # janela, header, barra lateral, barra de caminho/status
  model/
    file_item.rs     # GObject FileItem (nome, tipo, tamanho, mtime, ícone, etiqueta, seleção)
    directory.rs     # listagem assíncrona, monitor, ordenação, filtro de busca
  views/
    icon_view.rs     # gtk::GridView
    list_view.rs     # gtk::ColumnView (Nome, Modificado, Tamanho, Tipo)
    column_view.rs   # colunas encadeadas (estilo Finder) + painel de informações
    quick_look.rs    # prévia rápida (texto/markdown, imagem, PDF 1ª página se barato)
  widgets/
    file_tile.rs     # widget com snapshot() próprio — onde vivem as animações dos itens
    sidebar.rs
    path_bar.rs
  anim/
    mod.rs           # helpers: spring(), stagger(), flight(), shake(), confetti()
    particles.rs     # sistema de partículas leve (confete, papel picado)
  ops/
    file_ops.rs      # copiar, mover, renomear, lixeira, desfazer
    tags.rs          # etiquetas via xattr `user.xdg.tags` (fallback: arquivo JSON em ~/.local/share/burrow)
  style.css          # tokens e estilos (claro/escuro)
```

---

## Design — tokens

**Tipografia:** Inter (fallback: fonte do sistema). Base 13 px; títulos de seção da barra
lateral 11 px/600; nome da pasta no header 14 px/600; barra de status 11 px.

**Claro**
- Fundo da área de trabalho atrás da janela (só no mock): `#c9ced6`
- Janela `#ffffff` · raio 12 px · sombra `0 24px 60px rgba(20,24,32,.28)`
- Barra lateral `#f1f2f5`, borda `#e1e3e8`
- Texto `#1d1f23` · texto secundário `#6b7079` · divisórias `#e6e8ec`
- Destaque (acento) `#2f6fde` — configurável; opções: `#d9772b`, `#2f9e7e`, `#8a5cd6`
- Item selecionado: fundo do ícone `#e9edf3`, rótulo em pílula com o acento e texto branco
- Pasta: `#4f8fe6` (fundo) / `#79aef2` (frente)
- Etiquetas: Trabalho `#e0763a`, Pessoal `#3f9b6b`, Importante `#d4483b`, Ideias `#7a55c7`

**Escuro**
- Janela `#1f2127` · barra lateral `#18191e` · bordas `#2c2f36`
- Texto `#e6e7ea` · secundário `#9aa0aa`
- Seleção ativa `#3b7cf0`; seleção do caminho (colunas anteriores) `#3a3d45`

Seguir o tema do sistema (`gtk-application-prefer-dark-theme` / portal `color-scheme`).

## Design — layout

- **Janela sem decoração do sistema** (CSD própria). **Botões da janela à DIREITA**, ordem
  minimizar · maximizar · fechar, círculos de 13 px (`#e6b34a`, `#62b866`, `#e5675e`),
  depois do campo de busca. Arrastar a janela pelo header.
- **Barra lateral** (212 px): Favoritos (Recentes, pasta pessoal, Área de trabalho,
  Documentos, Downloads, Imagens, Projetos), Locais (Sistema de arquivos, volumes montados
  via `gio::VolumeMonitor`, Rede, Lixeira), Etiquetas. Itens com 28 px de altura, ícones de traço no acento.
- **Header** (52 px): voltar/avançar, nome da pasta, controle segmentado
  (Ícones · Lista · Colunas · Prévia), nova pasta, menu "mais", busca (190 px), botões da janela.
- **Conteúdo:** grade de ícones (células de ~112 px, ícone 64 px), lista com linhas zebradas
  de 30 px, ou colunas de 210 px + painel de informações (miniatura grande, nome,
  tipo · tamanho, criado, modificado, permissões `rwx` em monoespaçada, dono, etiquetas,
  botões "Abrir com…" e "Abrir terminal aqui").
- **Rodapé:** barra de caminho (28 px, segmentos clicáveis) + barra de status (24 px,
  "N de M itens selecionados · X GB disponíveis").
- **Prévia rápida:** painel flutuante de 600×560 sobre a janela escurecida
  (`rgba(28,32,40,.32)`), com fechar, tela cheia, "Abrir com <app padrão>" e rodapé de dicas.

## Comportamento

- Atalhos: `Espaço` prévia · `Enter` renomear · `Ctrl+O`/duplo clique abrir ·
  `Alt+←/→` voltar/avançar · `Alt+↑` pasta pai · `Ctrl+1..4` visualizações ·
  `Ctrl+Shift+N` nova pasta · `Delete` lixeira · `Shift+Delete` apagar ·
  `Ctrl+F` busca · `Ctrl+L` digitar caminho · `Ctrl+H` arquivos ocultos ·
  `Ctrl+Z` desfazer · `F4` abrir terminal aqui · digitar letras = ir ao item.
- Seleção: clique, `Ctrl`, `Shift`, laço (retângulo) na grade.
- Arrastar e soltar entre pastas, da barra lateral e de/para outros apps (`gdk::ContentProvider` com `text/uri-list`).
- Pastas com "mola": segurar um arquivo arrastado sobre uma pasta por 700 ms abre a pasta.
- Busca filtra a pasta atual na hora (`gtk::FilterListModel`); `Enter` busca recursivamente em background.
- "Abrir terminal aqui": usar o terminal padrão (`x-terminal-emulator`, depois
  `gnome-terminal`, depois `$TERMINAL`).

---

## Animações criativas e divertidas

Todas com molas (`adw::SpringAnimation`) ou curvas suaves, curtas (120–450 ms) e
**interrompíveis** — uma ação nova sempre cancela a anterior e parte do estado atual.
Nenhuma pode atrasar uma ação: a operação de arquivo acontece na hora e a animação é só a camada visual.

1. **Pasta que respira** — no hover, a pasta sobe 2 px e a "tampa" (camada da frente) gira
   ~8° como se abrisse um pouco. Arrastando um arquivo por cima, a tampa abre de vez e a pasta pulsa.
2. **Entrar numa pasta** — os itens novos entram em cascata (stagger de 12 ms por item,
   máx. 30 itens animados, o resto aparece direto) com escala 0.85→1 e uma mola com leve
   overshoot. Voltar faz o caminho inverso (os itens "encolhem" em direção à pasta de origem).
3. **Trocar ícones ⇄ lista** — transição tipo FLIP: cada item visível voa da posição antiga
   para a nova enquanto o ícone muda de tamanho. Só para os itens na tela.
4. **Lixeira comilona** — o arquivo voa em arco (curva de Bézier) até o item Lixeira na barra
   lateral, encolhendo e girando; a lixeira "mastiga" (squash and stretch) e ganha um
   contador por 1 s. `Ctrl+Z` faz o arquivo voltar voando para o lugar.
5. **Apagar de vez (Shift+Delete)** — o ícone vira tirinhas de papel picado que caem com gravidade (partículas).
6. **Copiar/mover** — um "fantasma" translúcido do ícone voa até a pasta de destino, que
   pula e mostra um selo "+1". Operações longas: barra de progresso fininha no rodapé que
   "enche como líquido" (ondulação leve na borda).
7. **Nova pasta** — a pasta "brota" do chão (escala Y 0→1 com overshoot) e já entra em modo renomear.
8. **Renomear** — ao confirmar, as letras do nome novo dão um flip rápido em sequência, tipo placa de aeroporto.
9. **Aplicar etiqueta** — explosãozinha de confete na cor da etiqueta saindo do item.
10. **Prévia rápida** — abre crescendo a partir do ícone (mola) e, ao fechar, volta encolhendo para ele.
11. **Seleção em laço** — borda tracejada "formiguinhas andando"; os itens dão um pulinho de 1 px ao entrar na seleção.
12. **Erros** — sem permissão: o cadeado treme ("não-não", shake horizontal). Busca sem
    resultados: a lupa balança e aparece "Nada por aqui… ainda".
13. **Pasta vazia** — uma bolinha de feno desenhada em código rola de um lado para o outro,
    com o texto "Tão vazio que dá eco". Para quando a janela perde o foco.
14. **Easter egg** — código Konami (↑↑↓↓←→←→BA): todos os ícones dão uma pirueta sincronizada.

Implementação: um único `adw::CallbackAnimationTarget` por widget animado, que só chama
`queue_draw()`; o `snapshot()` aplica transform/opacidade. As partículas ficam numa camada
de overlay (um widget só) que desenha todas num único snapshot e se desliga quando não há partículas vivas.

---

## Marcos

1. Esqueleto: janela CSD com o layout, CSS claro/escuro, barra lateral, navegação com histórico, barra de caminho.
2. Visualizações ícones e lista com listagem assíncrona, ordenação, seleção e atalhos.
3. Visualização em colunas + painel de informações; prévia rápida (texto, markdown, imagens).
4. Operações de arquivo: copiar, mover, renomear, lixeira, desfazer, arrastar e soltar, monitor.
5. Miniaturas freedesktop, etiquetas, volumes, busca recursiva.
6. Animações (lista acima), com a opção de desligar animações respeitada.
7. Medir as metas de desempenho e documentar os números no README.

A cada marco: `cargo clippy -- -D warnings`, `cargo fmt`, um commit, e rodar o app.

## Dependências de sistema (Debian/Ubuntu/Mint)

```
sudo apt install build-essential libgtk-4-dev libadwaita-1-dev
```

(Se a `libadwaita-1-dev` da distro for antiga demais para a crate, ajuste a feature de
versão da crate para a disponível — não compile libadwaita do zero.)
