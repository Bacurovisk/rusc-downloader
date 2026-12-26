# Acessibilidade

Queremos que qualquer pessoa consiga usar o Rusc Downloader, inclusive só com o teclado, com leitor de
tela ou com baixa visão. Esta página diz o que já existe, o que ainda falta e como avisar de uma barreira.

O Rusc ainda **não passou por uma avaliação formal** de acessibilidade nem por testes completos com
leitores de tela, e não declara conformidade com nenhuma norma, como as WCAG.

## Onde vale

- A janela, no Windows 10 1809 ou mais novo, 64 bits.
- O ícone na bandeja e o menu dele.
- A extensão para Chrome, Edge, Brave e Firefox.

## O que já existe

- Os botões só com ícone têm nome para leitores de tela e uma dica ao parar o mouse.
- As situações dos downloads aparecem em texto, não só por cor.
- A oferta de um link copiado não tira o foco do programa em que você está.
- As páginas da extensão usam controles nativos do navegador, com rótulos, e seguem o tema claro ou escuro.

## Barreiras conhecidas

- **Menu do download** (mudar a vez, mover para outra fila, verificar com o Defender): só abre com o botão
  direito do mouse. Ainda não há caminho pelo teclado.
- **Nome completo de um arquivo** com nome comprido: na janela, só aparece ao parar o mouse sobre ele.
- **Textos pequenos em cinza** (detalhes e data na lista): têm tamanho e cor fixos, e o contraste pode ser
  baixo para algumas pessoas.
- **Idioma**: a interface vem em português (Brasil) e inglês; outros idiomas podem ser criados num
  arquivo de texto (veja [Idiomas](docs/guia.md#idiomas)).

## Relatar uma barreira

[Abra uma issue](https://github.com/Bacurovisk/rusc-downloader/issues/new?template=problema.yml) e escolha
**Acessibilidade** no campo "Onde acontece". Ajuda dizer o que você tentou fazer, o que impediu e qual
tecnologia assistiva usa (por exemplo, NVDA, Narrador ou Lupa), com a versão.

Não é preciso explicar sua condição nem dar informações pessoais. Não há prazo garantido de correção.

## Ao mudar a interface

- Tudo o que se faz com o mouse deve ter um caminho pelo teclado, com o foco visível.
- Dê nome aos controles sem texto (`accessible-label` no Slint, `label` na extensão).
- Não use só a cor para passar uma informação.
- Confira os temas claro e escuro, e a escala de 200% do Windows.
- Se a mudança criar ou resolver uma barreira, atualize esta página.
