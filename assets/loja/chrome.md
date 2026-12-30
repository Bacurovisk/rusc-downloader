# Textos para as lojas

Para copiar no painel da [Chrome Web Store](https://chrome.google.com/webstore/devconsole), do
[Edge](https://partner.microsoft.com/dashboard/microsoftedge/) e da [Mozilla](https://addons.mozilla.org/developers/).
O passo a passo está no [guia de desenvolvimento](../../docs/desenvolvimento.md#publicar-na-chrome-web-store).

## Página em português

- **Idioma**: Português (Brasil)
- **Categoria**: Ferramentas
- **Ícone**: `extension/icons/icon128.png`
- **Captura de tela** (1280 × 800): `assets/loja/regras.png`
- **URL da página inicial**: `https://github.com/Bacurovisk/rusc-downloader`
- **URL de suporte**: `https://github.com/Bacurovisk/rusc-downloader/issues`

**Descrição** (no Firefox, troque `Segure Alt` por `Segure Ctrl`):

> Envia os downloads do navegador para o Rusc Downloader, um gerenciador de downloads gratuito e de código aberto para Windows.
>
> PRECISA DO PROGRAMA: instale antes o Rusc Downloader no Windows 10 ou 11 (64 bits): https://github.com/Bacurovisk/rusc-downloader/releases
>
> • Quando um download começa, o Rusc assume, com várias conexões e retomada se a internet cair.
> • Se o Rusc não responder, o navegador continua o download normalmente.
> • Clique com o botão direito num link e escolha "Baixar com Rusc".
> • Você decide o que capturar: tamanho mínimo, tipos de arquivo e sites ignorados.
> • Segure Alt ao clicar para deixar um download com o navegador.
> • Em português e inglês, seguindo o idioma do navegador.
>
> PRIVACIDADE: para baixar o arquivo, a extensão entrega ao Rusc, no seu próprio computador, o link, o nome do arquivo, a página de origem, os cookies desse link (inclusive os de login) e a identificação do navegador. Nada é enviado aos autores nem a terceiros. Sem anúncios e sem telemetria.
>
> Código-fonte (GPL-3.0): https://github.com/Bacurovisk/rusc-downloader

## Página em inglês

Vale para as três lojas. A descrição curta vem do pacote (`extension/_locales/en`).

- **Idioma**: English
- **Captura de tela** (1280 × 800): `assets/loja/regras-en.png`

**Descrição** (no Firefox, troque `Hold Alt` por `Hold Ctrl`):

> Sends your browser downloads to Rusc Downloader, a free and open source download manager for Windows.
>
> THE PROGRAM IS REQUIRED: first install Rusc Downloader on Windows 10 or 11 (64-bit): https://github.com/Bacurovisk/rusc-downloader/releases
>
> • When a download starts, Rusc takes over, using several connections and resuming if the internet drops.
> • If Rusc does not answer, the browser continues the download as usual.
> • Right-click a link and choose "Download with Rusc".
> • You decide what to capture: minimum size, file types and ignored sites.
> • Hold Alt while clicking to leave a download with the browser.
> • Available in English and Brazilian Portuguese, following the browser language.
>
> PRIVACY: to download the file, the extension hands Rusc, on your own computer, the link, the file name, the page it came from, the cookies for that link (including sign-in cookies) and the browser identification. Nothing is sent to the authors or to third parties. No ads and no telemetry.
>
> Source code (GPL-3.0): https://github.com/Bacurovisk/rusc-downloader

## Termos de pesquisa (só no Edge)

- **Português**: `gerenciador de downloads`, `baixar arquivos`, `acelerar downloads`, `retomar download`
- **Inglês**: `download manager`, `download accelerator`, `resume downloads`, `open source`

## Práticas de privacidade

**Finalidade única**:

> Enviar os downloads iniciados no navegador ao gerenciador de downloads Rusc Downloader, instalado no mesmo computador.

**Justificativa das permissões**:

- `downloads`

  > Perceber quando um download começa, ler link, nome e tamanho para aplicar as regras do usuário e cancelar o download no navegador depois que o Rusc o aceita. Se o Rusc falhar, o navegador continua o download.

- `contextMenus`

  > Mostrar os itens "Baixar com Rusc" (links) e "Baixar mídia com Rusc" (imagem, áudio e vídeo) no menu do botão direito.

- `nativeMessaging`

  > Entregar o download ao programa Rusc Downloader instalado no mesmo computador, que é a finalidade da extensão.

- `storage`

  > Guardar as regras de captura escolhidas pelo usuário (tamanho mínimo, tipos de arquivo, sites ignorados, tecla de pular) e, para quem usa o Rusc da Microsoft Store, a chave que liga a extensão a ele.

- `cookies`

  > Ler os cookies do link que está sendo baixado, para o Rusc conseguir baixar arquivos de sites em que o usuário já entrou. São lidos só no momento do download e só para aquele link.

- **Permissões de host** (`<all_urls>`)

  > Um download pode vir de qualquer site, e a leitura dos cookies do link exige acesso ao site dele. O script de conteúdo só verifica se a tecla de pular (Alt, Shift ou Ctrl) está apertada no clique; não lê nem altera a página. O acesso também cobre 127.0.0.1, por onde a extensão entrega o download ao Rusc da Microsoft Store, no mesmo computador.

**Código remoto**: Não, não estou usando código remoto.

**Uso de dados** (marque):

- Informações de autenticação (os cookies do link podem ser de login)
- Histórico da Web (o link do download e a página de origem)

Marque também as três declarações: não vender nem transferir dados a terceiros fora dos casos aprovados, não usá-los
para fins alheios à finalidade única e não usá-los para avaliar crédito.

**URL da política de privacidade**:
`https://github.com/Bacurovisk/rusc-downloader/blob/main/PRIVACY.md`

## Instruções de teste (para o revisor)

> The extension needs the free Windows program Rusc Downloader. 1) Install it from https://github.com/Bacurovisk/rusc-downloader/releases (no administrator rights needed). 2) Click the extension icon: it shows "Connected to Rusc" ("Conectado ao Rusc" in Portuguese). 3) Download any file larger than 1 MB: it is cancelled in the browser and continues in the Rusc window. Without the program, downloads stay in the browser.

## Notas da versão 0.7.0 (para o revisor)

> New in 0.7.0: support for the Microsoft Store edition of Rusc Downloader, which cannot register a native messaging host. After the user clicks "Connect" and accepts the question shown by the program, the extension talks to it over http://127.0.0.1 (ports 47600 to 47603), only on the same computer. Both sides authenticate every exchange with HMAC-SHA256 and a key generated locally. Native messaging is still tried first and works as before. No new permissions, no remote code. All code is plain, unminified JavaScript.

## Notas da versão 0.6.0 (para o revisor)

> Changes in 0.6.0: the interface (toolbar popup, options page and context menu) is now available in English and Brazilian Portuguese through chrome.i18n and _locales. The default locale is now English. No new permissions, no remote code, and no change to how downloads are captured. All code is plain, unminified JavaScript.
