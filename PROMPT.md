Leia o CLAUDE.md e os três arquivos em design/ antes de começar.

Construa o Burrow, um navegador de arquivos para Linux inspirado no Finder, em Rust + GTK4
(libadwaita só para as animações), seguindo exatamente o design, as metas de desempenho e a
lista de animações do CLAUDE.md.

Trabalhe pelos marcos na ordem. Ao fim de cada um: rode `cargo clippy -- -D warnings` e
`cargo fmt`, faça um commit, rode o app e me diga em duas linhas o que dá para testar.
Se faltar alguma dependência de sistema, me passe o comando apt exato em vez de contornar.

Comece verificando as versões estáveis atuais das crates gtk4 e libadwaita e a versão da
libadwaita instalada no meu sistema (`pkg-config --modversion libadwaita-1`), e escolha as
features compatíveis.
