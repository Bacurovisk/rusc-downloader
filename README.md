<p align="right"><b>Português</b> · <a href="README.en.md">English</a></p>

<p align="center"><img src="docs/imagens/icone.png" width="104" alt="Ícone do Rusc Downloader"></p>

<h1 align="center">Rusc Downloader</h1>

<p align="center">
<b>O gerenciador de downloads para Windows que é leve, direto e 100% gratuito.</b><br>
Arquivos, vídeos e fotos das redes sociais numa lista só, com filas, horários e retomada de verdade.<br>
<sub>Código aberto, escrito em Rust. Em português e inglês. Sem anúncios, sem conta e sem telemetria.</sub>
</p>

<p align="center">
<a href="../../releases/latest"><img src="https://img.shields.io/github/v/release/Bacurovisk/rusc-downloader?label=vers%C3%A3o&color=2ea44f" alt="Versão mais recente"></a>
<a href="../../releases"><img src="https://img.shields.io/github/downloads/Bacurovisk/rusc-downloader/total?label=downloads&logo=github" alt="Total de downloads"></a>
<a href="../../actions/workflows/ci.yml"><img src="../../actions/workflows/ci.yml/badge.svg" alt="Situação do CI"></a>
<img src="https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-0078d4" alt="Windows 10 e 11, 64 bits">
<img src="https://img.shields.io/badge/feito%20em-Rust-dea584?logo=rust" alt="Feito em Rust">
<a href="LICENSE"><img src="https://img.shields.io/badge/licen%C3%A7a-GPL--3.0-blue" alt="Licença GPL-3.0"></a>
</p>

<h3 align="center">
<a href="../../releases/latest">⬇ Baixar</a> &nbsp;·&nbsp;
<a href="#extensão-do-navegador">🧩 Extensão do navegador</a> &nbsp;·&nbsp;
<a href="docs/guia.md">📖 Guia completo</a> &nbsp;·&nbsp;
<a href="../../issues/new/choose">💬 Problemas e ideias</a>
</h3>

<p align="center">
<a href="https://apps.microsoft.com/detail/9n62127cbkcx?referrer=appbadge&mode=full"><img src="https://get.microsoft.com/images/pt-br%20light.svg" width="200" alt="Rusc Downloader na Microsoft Store, para o Windows 11"></a>
</p>

<p align="center">
<picture>
<source media="(prefers-color-scheme: light)" srcset="docs/imagens/janela-clara.png">
<img src="docs/imagens/janela-escura.png" width="820" alt="Janela do Rusc: downloads em andamento com progresso, velocidade e tempo restante, um esperando a vez na fila e outros já concluídos">
</picture>
</p>

<details>
<summary><b>Mais imagens: busca, filas, regras, configurações e extensão</b></summary>
<p align="center">
<br><b>Busca por nome, site ou data</b><br>
<img src="docs/imagens/busca.png" width="720" alt="A busca aberta, com a lista filtrada pelo que foi digitado"><br><br>
<b>Fila com horário, dias da semana e ação ao terminar</b><br>
<img src="docs/imagens/fila.png" width="720" alt="Painel de edição de uma fila: nome, limite de downloads, horário, dias da semana e o que fazer com o PC no fim"><br><br>
<b>Regras automáticas</b><br>
<img src="docs/imagens/regras.png" width="720" alt="Lista de regras: o tipo do arquivo e o site escolhem a subpasta e a fila"><br><br>
<b>Configurações</b><br>
<img src="docs/imagens/configuracoes.png" width="720" alt="Tela de configurações: velocidade máxima, limite total, regras, plugins, vídeos, idioma e atualizações"><br><br>
<b>Regras de captura da extensão</b><br>
<img src="assets/loja/regras.png" width="720" alt="Página de regras da extensão do navegador">
</p>
</details>

## Conteúdo

| Comece aqui | Usando | Para desenvolvedores |
|---|---|---|
| [Baixar e instalar](#baixar-e-instalar) | [Guia completo](docs/guia.md) | [Arquitetura](docs/desenvolvimento.md#arquitetura) |
| [Extensão do navegador](#extensão-do-navegador) | [Dúvidas comuns](#dúvidas-comuns) | [Compilar](docs/desenvolvimento.md#compilar) |
| [Recursos](#recursos) | [Privacidade e segurança](#privacidade-e-segurança) | [Escrever um plugin](plugins/README.md) |
| [Por que o Rusc](#por-que-o-rusc) | [O que vem por aí](#o-que-vem-por-aí) | [Contribuir](#contribuir) |

## Baixar e instalar

Baixe **`rusc-downloader-<versão>-setup-x64.exe`** no [**lançamento mais recente**](../../releases/latest),
abra e pronto. Funciona no Windows 10 (1809 ou mais novo) e no Windows 11, de 64 bits, sem administrador e sem
instalar nada antes.

> [!NOTE]
> Os executáveis ainda **não têm assinatura digital**, então o SmartScreen pode mostrar "O Windows protegeu o
> computador" na primeira vez. Clique em **Mais informações** e em **Executar assim mesmo**. Se quiser, antes
> [confira o arquivo](#conferir-o-arquivo).
> No Windows 11, a versão da [Microsoft Store](https://apps.microsoft.com/detail/9N62127CBKCX) é assinada pela loja e não mostra esse aviso.

**Outras formas de instalar**

| Forma | Como |
|---|---|
| Microsoft Store | [Rusc Downloader na loja](https://apps.microsoft.com/detail/9N62127CBKCX), para o Windows 11. Atualiza pela loja e tem [algumas diferenças](docs/guia.md#versão-da-microsoft-store) |
| Microsoft Store, sem abrir a loja | [Baixar o instalador](https://get.microsoft.com/installer/download/9n62127cbkcx?referrer=appbadge) da Microsoft, que instala a mesma versão da linha de cima. Para não passar pela Microsoft, use o `setup-x64.exe` acima |
| Scoop | `scoop install https://github.com/Bacurovisk/rusc-downloader/releases/latest/download/rusc-downloader.json` |
| Portátil | Extraia `rusc-downloader-<versão>-x64.zip` numa pasta e abra `rusc-core.exe --open` |
| winget | `winget install Bacurovisk.RuscDownloader`, depois que a Microsoft aceitar o pacote (em análise) |

<details>
<summary><b>O que o instalador faz, como atualizar e como desinstalar</b></summary>

- **Instalar** copia o programa para `%LOCALAPPDATA%\Programs\Rusc Downloader`, cria o atalho no menu Iniciar (na
  área de trabalho, se você marcar) e registra a captura pelo navegador. Tudo só para o seu usuário.
- **Atualizar** é pela própria janela (veja [Atualizações do Rusc](docs/guia.md#atualizações-do-rusc)) ou
  instalando por cima, com o Rusc aberto mesmo: ele salva o progresso, fecha, é trocado e volta. A lista, as filas
  e as configurações continuam. A 0.1.0 ainda não se atualiza pela janela: dela para a seguinte, instale por cima.
- **Desinstalar** (Configurações do Windows → Aplicativos) remove o programa, os atalhos, o início com o Windows e
  o registro nos navegadores, e pergunta se deve apagar também a lista, as configurações, os plugins, os
  idiomas que você criou e os componentes de vídeo. Os arquivos que você baixou nunca são apagados.

</details>

<a id="conferir-o-arquivo"></a>
<details>
<summary><b>Conferir o arquivo antes de abrir</b></summary>

Compare o resultado deste comando com o `SHA256SUMS` do lançamento:

```powershell
Get-FileHash arquivo.exe
```

Ou confirme, com o [GitHub CLI](https://cli.github.com/), que ele saiu do código deste repositório:

```powershell
gh attestation verify arquivo.exe -R Bacurovisk/rusc-downloader
```

</details>

## Extensão do navegador

Com ela, os downloads do navegador vão direto para o Rusc. Instale o programa primeiro e depois a extensão:

| Navegador | Onde instalar |
|---|---|
| **Chrome** e **Brave** | [Chrome Web Store](https://chromewebstore.google.com/detail/rusc-downloader/nolnkpgjmjgjnlchkjglelpeffgcedak) |
| **Edge** | [Complementos do Edge](https://microsoftedge.microsoft.com/addons/detail/lpmcfpcfpfgjfpclnpebcanplohmamfk) |
| **Firefox** | [Firefox Add-ons](https://addons.mozilla.org/addon/rusc-downloader/) |

Clique no ícone da extensão: deve aparecer **Conectado ao Rusc**. Você escolhe o tamanho mínimo, os tipos de arquivo
e os sites que ela captura. Para deixar um download com o navegador, segure **Alt** ao clicar no link (**Ctrl** no
Firefox). Se o Rusc não responder, o navegador baixa normalmente. O Rusc da Microsoft Store precisa ser
[conectado uma vez](docs/extensao.md#conectar-ao-rusc-da-microsoft-store) a cada navegador. [Todos os detalhes da extensão](docs/extensao.md).

## Recursos

<table>
<tr>
<td width="50%" valign="top"><b>⚡ Rápido e à prova de queda</b><br>Até 32 conexões por arquivo. Caiu a internet ou a energia? O download continua de onde parou.</td>
<td width="50%" valign="top"><b>🎬 Vídeos e redes sociais</b><br>Vídeos do YouTube e de muitos outros sites, só o áudio em MP3, e fotos de posts públicos do Instagram, Facebook, X, TikTok e Pinterest.</td>
</tr>
<tr>
<td valign="top"><b>🗓 Filas com horário</b><br>Baixe de madrugada, limite quantos vão ao mesmo tempo e deixe o PC suspender, hibernar ou desligar no fim.</td>
<td valign="top"><b>🗂 Tudo no lugar certo</b><br>Regras mandam cada tipo de arquivo ou site para a subpasta e a fila que você escolheu. A busca acha downloads antigos.</td>
</tr>
<tr>
<td valign="top"><b>🧩 Captura sem truques</b><br>Extensão para Chrome, Edge, Brave e Firefox, e oferta para baixar os links que você copia.</td>
<td valign="top"><b>🛡 Do lado da segurança</b><br>Arquivos marcados como vindos da internet, verificação opcional com o Defender e atualizações com assinatura conferida.</td>
</tr>
</table>

**Em detalhes:**

<details>
<summary><b>Downloads</b></summary>

- **Várias conexões por arquivo** (até 32), em HTTP e HTTPS.
- **Retomada** depois de pausa, queda de rede, fechamento do programa ou desligamento do PC. O progresso só é salvo
  depois que os dados estão no disco, num banco à prova de queda (SQLite em modo WAL).
- **Gravação direta** no arquivo, já reservado no tamanho final: não há a etapa de "montar" as partes no fim.
- **Atualizar link**: o endereço expirou? Cole o novo e continue o mesmo download.
- **Limite de velocidade** para os downloads e limite de quantos baixam ao mesmo tempo.
- [Como um download funciona por dentro](docs/desenvolvimento.md#como-um-download-funciona)

</details>

<details>
<summary><b>Vídeos, música e fotos</b></summary>

- **Cole o link da página** e clique em **Adicionar**: o vídeo entra na fila como qualquer download.
- **Qualidade** padrão nas configurações (até 1080p, de fábrica) ou escolhida na hora: melhor, 1080p, 720p, 480p ou só
  o áudio em MP3.
- **Fotos e vídeos de posts públicos** do Instagram, Facebook, X, TikTok e Pinterest. Um post com vários itens vira
  uma pasta.
- O trabalho é feito pelo [yt-dlp](https://github.com/yt-dlp/yt-dlp), com o ffmpeg e o Deno. Se faltarem no PC, o Rusc
  oferece baixá-los das páginas oficiais com um clique, e avisa quando há versão nova do yt-dlp e do Deno.
- Ainda não baixa listas inteiras, transmissões ao vivo nem conteúdo que exige login. Respeite os direitos de quem
  publicou e as regras de cada site.
- [Tudo sobre vídeos e redes sociais](docs/guia.md#vídeos-yt-dlp)

</details>

<details>
<summary><b>Filas, horários e regras</b></summary>

- **Várias filas**, cada uma com o seu limite de downloads ao mesmo tempo, e um limite total opcional.
- **Agendador** por fila: horário de início e fim, dias da semana e **Iniciar agora** para não esperar.
- **Mude a vez** de quem espera, ou mova para outra fila, com o botão direito.
- **Ação ao terminar**: suspender, hibernar ou desligar o PC, com 1 minuto para cancelar.
- **Regras automáticas**: o tipo do arquivo e o site escolhem a subpasta e a fila.
- [Filas e agendador](docs/guia.md#filas-e-agendador) · [Ação ao terminar](docs/guia.md#ação-ao-terminar-uma-fila) ·
  [Regras automáticas](docs/guia.md#regras-automáticas)

</details>

<details>
<summary><b>Janela, bandeja, área de transferência e idiomas</b></summary>

- **A janela só existe quando você precisa.** Feche-a e os downloads continuam no ícone perto do relógio, que também
  pausa ou retoma tudo e pode iniciar com o Windows (desligado por padrão).
- **Abrir** e **Abrir pasta** em cada download concluído. Se o arquivo foi apagado da pasta, ele aparece riscado e pode
  sair da lista.
- **Busca** (lupa ou **Ctrl+F**) por nome, site, data ou mês, mesmo com milhares de downloads.
- **Link copiado** de arquivo ou de vídeo é oferecido na janela. Nada é baixado sem o seu clique, e dá para desligar.
- **Em português e inglês**, seguindo o idioma do Windows. Dá para criar ou corrigir um idioma num arquivo de texto, sem
  compilar nada.
- [Idiomas](docs/guia.md#idiomas) · [A janela, botão por botão](docs/guia.md#janela) · [Bandeja](docs/guia.md#bandeja-do-sistema) ·
  [Área de transferência](docs/guia.md#área-de-transferência)

</details>

<details>
<summary><b>Plugins em Lua (experimental)</b></summary>

- **Dois vêm junto**, para instalar se quiser: baixar a versão mais nova de um projeto do GitHub e avisar no Telegram
  quando um download termina.
- **Isolados**: cada plugin roda num processo separado, sem acesso aos seus arquivos, e só nos sites que declarou. O
  Rusc mostra o que ele pode fazer antes de você instalar.
- [Como usar plugins](docs/guia.md#plugins-experimental) · [Escrever o seu](plugins/README.md)

</details>

## Por que o Rusc

| O que costuma incomodar | No Rusc |
|---|---|
| Esperar o programa "montar" o arquivo no fim | Cada conexão grava direto na posição certa; no fim o arquivo só é renomeado |
| Perder o download quando o PC desliga | O progresso é salvo a cada 3 segundos, aproximadamente |
| Link que expira no meio | **Atualizar link** continua o mesmo arquivo |
| Janela pesada aberta o tempo todo | O núcleo fica sozinho na bandeja; a janela é outro programa e pode ser fechada |
| Captura do navegador com injeção de DLL | Só APIs oficiais, por uma extensão publicada nas lojas |
| Versão paga, anúncios ou conta | Grátis, com o código aberto, hoje e sempre |

O que nenhum programa resolve: o limite do próprio servidor e o da sua internet.

## Dúvidas comuns

<details>
<summary><b>A extensão mostra "Rusc indisponível"</b></summary>

Atualize o Rusc: a extensão das lojas precisa da versão 0.3.0 ou mais nova (no Edge, da 0.3.1). Se você já usava a
extensão carregada pela pasta, remova-a, para as duas não capturarem o mesmo download. Na versão da Microsoft Store,
[conecte o navegador](docs/extensao.md#conectar-ao-rusc-da-microsoft-store) e deixe o Rusc aberto na bandeja.
[Mais sobre a extensão](docs/extensao.md#instalar-a-extensão).

</details>

<details>
<summary><b>Um vídeo parou de baixar</b></summary>

Os sites mudam com frequência. Abra **Configurações** e use **Procurar atualizações** nos componentes de vídeo: é a
primeira coisa a tentar.

</details>

<details>
<summary><b>O Rusc não abre depois de atualizar para a 0.3.0 ou a 0.3.1</b></summary>

[Baixe a versão mais recente](../../releases/latest) e instale por cima. A lista e as filas continuam.
[O que aconteceu](docs/guia.md#atualizações-do-rusc).

</details>

<details>
<summary><b>Onde ficam a lista e as configurações?</b></summary>

Em `%LOCALAPPDATA%\Rusc Downloader`, só no seu PC (na versão da Microsoft Store, em
[outra pasta](docs/guia.md#versão-da-microsoft-store)). O registro para investigar problemas é o `rusc-core.log`, na mesma
pasta.

</details>

## Privacidade e segurança

- **Nada vai para os autores.** Não há telemetria, conta nem anúncio. O Rusc fala com os sites de onde você baixa, com
  o GitHub, para procurar versões novas, e com os sites dos plugins que você ligar. Os detalhes estão na
  [política de privacidade](PRIVACY.md).
- **Arquivos marcados.** O que você baixa recebe o Mark-of-the-Web pela API oficial do Windows, para o SmartScreen e o
  Office saberem que veio da internet. [Como funciona](docs/guia.md#segurança-dos-arquivos-baixados).
- **Verificação com o Microsoft Defender**, se você ligar: automática ao concluir ou avulsa pelo botão direito, com o
  resultado na lista. Se outro antivírus estiver ativo, o Rusc mostra o nome dele no lugar da opção.
- **Atualização conferida.** O Rusc só instala uma versão nova com a assinatura do projeto, e só depois do seu clique.
- **Falha de segurança?** Não abra uma issue: siga a [política de segurança](SECURITY.md).

<a id="objetivos"></a>

## O que vem por aí

- Vídeos: listas de reprodução inteiras e sites que exigem login.
- Assinatura digital do Windows no instalador, para o SmartScreen não avisar também nele.

Tem uma ideia? [Conte aqui](../../issues/new/choose).

## Contribuir

Toda ajuda é bem-vinda: relatar um problema, sugerir, melhorar um texto ou enviar código. Comece pelo
[guia de contribuição](CONTRIBUTING.md) e pelo [Código de Conduta](CODE_OF_CONDUCT.md). A situação da acessibilidade
está em [ACCESSIBILITY.md](ACCESSIBILITY.md).

| Pasta | O que tem |
|---|---|
| [`crates/`](crates) | O programa: núcleo, janela, ponte com o navegador, executor de plugins, traduções e protocolo |
| [`extension/`](extension) | A extensão do navegador |
| [`plugins/`](plugins) | Os plugins oficiais e o guia para escrever um |
| [`installer/`](installer) | O instalador, o pacote da Microsoft Store e os scripts de publicação |
| [`docs/`](docs) | [Guia](docs/guia.md), [extensão](docs/extensao.md) e [desenvolvimento](docs/desenvolvimento.md) |

## Licença

[GPL-3.0-or-later](LICENSE). O Rusc Downloader é e sempre será gratuito.
