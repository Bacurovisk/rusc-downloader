# Extensão do navegador

Para Chrome, Edge, Brave e Firefox. No Firefox alguns detalhes são diferentes: veja
[Extensão no Firefox](#extensão-no-firefox).

## Instalar a extensão

O instalador do Rusc já registra o `rusc-host.exe` nos navegadores. Falta a extensão, uma vez só (na versão da
Microsoft Store, depois dela é preciso também [conectar](#conectar-ao-rusc-da-microsoft-store)):

- **Chrome e Brave**: abra a página do Rusc na [Chrome Web Store](https://chromewebstore.google.com/detail/rusc-downloader/nolnkpgjmjgjnlchkjglelpeffgcedak)
  e clique em **Usar no Chrome** (no Brave, o botão equivalente).
- **Edge**: abra a página do Rusc nos [Complementos do Edge](https://microsoftedge.microsoft.com/addons/detail/lpmcfpcfpfgjfpclnpebcanplohmamfk)
  e clique em **Obter**.
- **Firefox**: abra a página do Rusc no [Firefox Add-ons](https://addons.mozilla.org/addon/rusc-downloader/) e clique
  em **Adicionar ao Firefox**.

Depois clique no ícone da extensão: deve aparecer **Conectado ao Rusc**. Se aparecer **Rusc indisponível**,
atualize o Rusc: a extensão das lojas precisa da 0.3.0 ou mais nova (no Edge, da 0.3.1).

Se você já usava a extensão carregada pela pasta, remova-a antes: as duas juntas capturariam o mesmo download.

## Conectar ao Rusc da Microsoft Store

Só para o Rusc instalado pela [Microsoft Store](https://apps.microsoft.com/detail/9N62127CBKCX), que não tem o registro nos
navegadores. Precisa da extensão 0.7.0 ou mais nova. Uma vez em cada navegador:

1. Clique no ícone da extensão e em **Usa o Rusc da Microsoft Store? Conectar…**.
2. Na página que abrir, clique em **Conectar** e deixe o navegador abrir o Rusc.
3. O Rusc pergunta se pode conectar: responda **Sim**. Aceite só se foi você que clicou em **Conectar**.
4. Se ele perguntar sobre iniciar com o Windows, **Sim** é o recomendado: com o Rusc fechado, a captura não funciona e
   os downloads ficam com o navegador.

A página mostra **Conectado ao Rusc**. Se um dia o Rusc estiver fechado, o mesmo botão o abre.

A extensão passa a falar com o Rusc por uma conexão que não sai do computador (`127.0.0.1`, portas 47600 a 47603), que
só abre depois do seu **Sim**. Sites não conseguem usá-la: cada pedido é assinado com uma chave que só a sua
extensão e o seu Rusc conhecem, e o Rusc também prova quem é antes de receber qualquer link ou cookie.
O Rusc instalado pelo GitHub não usa essa conexão e não abre porta nenhuma.

## Como funciona no Chrome, no Edge e no Brave

Testada no Chrome, no Edge e no Brave (Windows). O Brave usa o mesmo registro feito
pelo `rusc-host.exe --install`; não precisa de passo extra.

A extensão captura os downloads do navegador e os entrega ao Rusc, **sem hooks nem injeção
de DLL**: usa só as APIs oficiais (`chrome.downloads` e native messaging).

O caminho de um download:

1. Quando um download começa, o navegador pergunta o nome do arquivo
   (`downloads.onDeterminingFilename`). Nessa hora já se sabe a URL final, o nome, o tamanho
   e o tipo, e nada foi gravado ainda.
2. Se as regras mandam capturar, a extensão envia URL, nome, página de origem (`Referer`),
   cookies do site e o `User-Agent` do navegador ao `rusc-host.exe`, que repassa ao núcleo
   pelo named pipe (iniciando o `rusc-core.exe` se ele estiver fechado). Sem o `rusc-host.exe`, usa a
   [conexão local](#conectar-ao-rusc-da-microsoft-store), se este navegador já foi conectado.
3. Se o Rusc aceitou, o download do navegador é cancelado e some da lista; o ícone da extensão
   mostra ✓. Se o Rusc não respondeu em 12 s (ou recusou), **o navegador continua o download
   normalmente** e o ícone mostra `!`.

Recursos:

- **Menu de contexto** "Baixar com Rusc" em links e "Baixar mídia com Rusc" em vídeo, áudio
  e imagem (se o Rusc falhar, baixa pelo navegador). Links de páginas de vídeo (YouTube, Vimeo etc.) e de posts de redes sociais não
  são enviados pela extensão, por causa das regras das lojas: o ícone mostra `!`. Para baixá-los, veja
  [Vídeos (yt-dlp)](guia.md#vídeos-yt-dlp).
- **Regras** (botão da extensão → *Regras de captura…*): ligar/desligar a captura, tamanho
  mínimo (padrão 1 MB), capturar só certas extensões, nunca capturar certas extensões ou sites.
- **Tecla para pular** (padrão **Alt**, configurável: Shift, Ctrl ou nenhuma): segure-a ao
  clicar no link e o download fica com o navegador. O Ctrl só vale no clique, para atalhos como
  Ctrl+C não contarem. No popup há também *Pular o próximo*.
- Sempre ficam com o navegador: janelas anônimas, links `blob:`/`data:`, downloads sem
  tamanho conhecido (a menos que a extensão do arquivo esteja na lista de captura) e os
  iniciados pela própria extensão.
- Limitação: downloads que dependem de um formulário (POST) não podem ser repetidos pelo
  Rusc; para eles, segure a tecla de pular ou ponha o site na lista de ignorados.
- Os cookies ficam só no banco local (`rusc.db`) e são apagados quando o download termina.

## Extensão no Firefox

É a mesma pasta `extension`, para o Firefox 140 ou mais novo no computador. Regras, menu de contexto, popup e
o envio ao Rusc são os mesmos. O que muda:

- **A captura acontece com o download já iniciado.** O Firefox não tem o
  `downloads.onDeterminingFilename`; a extensão usa o `downloads.onCreated`. O download aparece por um
  instante na lista do Firefox e só é cancelado depois que o Rusc aceita. Se o Rusc não responder, ele
  segue no Firefox sem recomeçar.
- Se o Firefox terminar antes de o Rusc responder (arquivo pequeno em conexão rápida), o arquivo fica
  com o Firefox e não é baixado de novo.
- **A tecla de pular é o Ctrl**, porque no Firefox Alt + clique num link não faz nada. Também pode ser Shift.
- Em abas contêiner, os cookies enviados são os do contêiner de onde veio o download.
- Ao instalar, o Firefox avisa que a extensão transmite a atividade de navegação e o conteúdo de sites:
  são o link, a página de origem e os cookies do download, enviados só ao Rusc, no seu PC. A Mozilla
  exige declarar isso também quando o destino é um programa local.

## Carregar pela pasta

Só é preciso para testar mudanças no código ou para não usar as lojas. A extensão vai junto, na pasta
`extension` do programa (no Firefox, veja [Testar no Firefox](desenvolvimento.md#testar-no-firefox)):

1. Abra a página de extensões e ligue o modo do desenvolvedor:
   - **Chrome**: `chrome://extensions`, **Modo do desenvolvedor** (canto superior direito).
   - **Brave**: `brave://extensions`, igual ao Chrome.
   - **Edge**: `edge://extensions`, **Modo de desenvolvedor** (à esquerda).
2. Clique em **Carregar sem compactação** (no Edge, **Carregar descompactada**), cole
   `%LOCALAPPDATA%\Programs\Rusc Downloader` na barra de endereço da janela que abrir e escolha a pasta
   `extension`. Se instalou pelo Scoop, ela fica em `%USERPROFILE%\scoop\apps\rusc-downloader\current`.
3. Clique no ícone da extensão: deve aparecer **Conectado ao Rusc**.

Depois de atualizar o Rusc, clique em **Recarregar** (↻) na extensão, ou reinicie o navegador.

O ID da extensão carregada pela pasta deve ser `fpdmlbnfgnmbndknmipdohabmeohhjgo` (fixo graças ao campo `key`
do `manifest.json`); o da Chrome Web Store é
`nolnkpgjmjgjnlchkjglelpeffgcedak` e o da loja do Edge, `lpmcfpcfpfgjfpclnpebcanplohmamfk`. O host autoriza os três. Para autorizar outro ID:
`rusc-host.exe --install --extension-id <ID>`.
