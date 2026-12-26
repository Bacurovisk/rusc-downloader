# Textos para a Chrome Web Store

Para copiar no [painel do desenvolvedor](https://chrome.google.com/webstore/devconsole). O passo a passo está no
[guia de desenvolvimento](../../docs/desenvolvimento.md#publicar-na-chrome-web-store).

## Página da loja

- **Idioma**: Português (Brasil)
- **Categoria**: Ferramentas
- **Ícone**: `extension/icons/icon128.png`
- **Captura de tela** (1280 × 800): `assets/loja/regras.png`
- **URL da página inicial**: `https://github.com/Bacurovisk/rusc-downloader`
- **URL de suporte**: `https://github.com/Bacurovisk/rusc-downloader/issues`

**Descrição**:

> Envia os downloads do navegador para o Rusc Downloader, um gerenciador de downloads gratuito e de código aberto para Windows.
>
> PRECISA DO PROGRAMA: instale antes o Rusc Downloader no Windows 10 ou 11 (64 bits): https://github.com/Bacurovisk/rusc-downloader/releases
>
> • Quando um download começa, o Rusc assume, com várias conexões e retomada se a internet cair.
> • Se o Rusc não responder, o navegador continua o download normalmente.
> • Clique com o botão direito num link e escolha "Baixar com Rusc".
> • Você decide o que capturar: tamanho mínimo, tipos de arquivo e sites ignorados.
> • Segure Alt ao clicar para deixar um download com o navegador.
>
> PRIVACIDADE: para baixar o arquivo, a extensão entrega ao Rusc, no seu próprio computador, o link, o nome do arquivo, a página de origem, os cookies desse link (inclusive os de login) e a identificação do navegador. Nada é enviado aos autores nem a terceiros. Sem anúncios e sem telemetria.
>
> Código-fonte (GPL-3.0): https://github.com/Bacurovisk/rusc-downloader

## Práticas de privacidade

**Finalidade única**:

> Enviar os downloads iniciados no navegador ao gerenciador de downloads Rusc Downloader, instalado no mesmo computador.

**Justificativa das permissões**:

- `downloads`

  > Perceber quando um download começa, ler link, nome e tamanho para aplicar as regras do usuário e cancelar o download no navegador depois que o Rusc o aceita. Se o Rusc falhar, o navegador continua o download.

- `contextMenus`

  > Mostrar os itens "Baixar com Rusc" (links) e "Baixar mídia com Rusc" (imagem, áudio e vídeo) no menu do botão direito.

- `nativeMessaging`

  > Entregar o download ao programa Rusc Downloader instalado no mesmo computador. É a única forma de comunicação da extensão e a sua finalidade.

- `storage`

  > Guardar as regras de captura escolhidas pelo usuário (tamanho mínimo, tipos de arquivo, sites ignorados, tecla de pular).

- `cookies`

  > Ler os cookies do link que está sendo baixado, para o Rusc conseguir baixar arquivos de sites em que o usuário já entrou. São lidos só no momento do download e só para aquele link.

- **Permissões de host** (`<all_urls>`)

  > Um download pode vir de qualquer site, e a leitura dos cookies do link exige acesso ao site dele. O script de conteúdo só verifica se a tecla de pular (Alt, Shift ou Ctrl) está apertada no clique; não lê nem altera a página.

**Código remoto**: Não, não estou usando código remoto.

**Uso de dados** (marque):

- Informações de autenticação (os cookies do link podem ser de login)
- Histórico da Web (o link do download e a página de origem)

Marque também as três declarações: não vender nem transferir dados a terceiros fora dos casos aprovados, não usá-los
para fins alheios à finalidade única e não usá-los para avaliar crédito.

**URL da política de privacidade**:
`https://github.com/Bacurovisk/rusc-downloader/blob/main/PRIVACY.md`

## Instruções de teste (para o revisor)

> The extension needs the free Windows program Rusc Downloader. 1) Install it from https://github.com/Bacurovisk/rusc-downloader/releases (no administrator rights needed). 2) Click the extension icon: it shows "Conectado ao Rusc". 3) Download any file larger than 1 MB: it is cancelled in the browser and continues in the Rusc window. Without the program, downloads stay in the browser.
