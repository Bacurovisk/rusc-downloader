# Textos para a Microsoft Store

Para copiar no [Partner Center](https://partner.microsoft.com/dashboard/apps-and-games/overview) ao enviar o Rusc. O
passo a passo está no [guia de desenvolvimento](../../docs/desenvolvimento.md#publicar-na-microsoft-store).

Os nomes de sites e de outros produtos ficam de fora da página: a loja não aceita marcas de terceiros sem
permissão.

## Preço e disponibilidade

- **Mercados**: todos
- **Preço**: gratuito, sem período de teste

## Propriedades

- **Categoria**: Utilities & tools (Utilitários e ferramentas)
- **Coleta ou transmite informações pessoais**: sim (o link e os cookies vão para o site do arquivo)
- **Política de privacidade**: `https://github.com/Bacurovisk/rusc-downloader/blob/main/PRIVACY.md`
- **Site**: `https://github.com/Bacurovisk/rusc-downloader`
- **Suporte**: `https://github.com/Bacurovisk/rusc-downloader/issues`

## Classificação etária

Responda ao questionário como um **utilitário**: sem violência, sexo, drogas, apostas nem linguagem imprópria, sem
compras, sem conversa entre usuários e sem localização. Se perguntarem se dá acesso à internet ou a conteúdo que
não é do Rusc, a resposta é sim: ele baixa o que o usuário pedir.

## Página em português (Brasil)

**Capturas de tela** (`docs/imagens`): `janela-escura.png`, `busca.png`, `fila.png`, `regras.png` e `janela-clara.png`

**Descrição curta**:

> Gerenciador de downloads leve, gratuito e de código aberto: várias conexões por arquivo, retomada, filas com horário e captura pelo navegador.

**Descrição**:

> O Rusc Downloader é um gerenciador de downloads leve, gratuito e de código aberto. Baixar vídeos é opcional e depende de três componentes gratuitos de terceiros (yt-dlp, FFmpeg e Deno), que o Rusc só baixa das páginas oficiais se você clicar em "Baixar componentes".
>
> RÁPIDO E À PROVA DE QUEDA
> • Até 32 conexões por arquivo.
> • Caiu a internet ou a energia? O download continua de onde parou.
> • O link expirou? Cole o novo e continue o mesmo arquivo.
>
> ORGANIZADO
> • Várias filas, com horário, dias da semana e limite de downloads ao mesmo tempo.
> • Regras mandam cada tipo de arquivo ou site para a pasta e a fila certas.
> • Busca por nome, site ou data.
> • Suspender, hibernar ou desligar o PC quando a fila terminar, com 1 minuto para cancelar.
>
> NAVEGADOR
> • Com a extensão gratuita do Rusc, publicada na loja do seu navegador, os downloads vão direto para ele. Para isso, o Rusc se registra nos navegadores; dá para desligar nas configurações.
> • Links copiados são oferecidos na janela. Nada é baixado sem o seu clique.
>
> VÍDEOS E ÁUDIO (OPCIONAL)
> • Cole o link da página e escolha a qualidade, ou só o áudio. Baixe apenas o que você tem o direito de baixar.
>
> PLUGINS (OPCIONAL)
> • Pequenos programas em Lua acrescentam funções. Rodam isolados, sem acesso aos seus arquivos. Dois vêm junto, desligados, e nenhum é instalado sem a sua confirmação.
>
> PRIVACIDADE
> • Sem anúncios, sem conta e sem telemetria. A lista de downloads fica só no seu PC.
>
> Antes de desinstalar, desmarque "Captura pelo navegador" nas configurações, para o Rusc sair também do registro dos navegadores.
>
> Em português e inglês. Código-fonte (GPL-3.0): https://github.com/Bacurovisk/rusc-downloader

**Recursos do produto** (um por linha):

- Até 32 conexões por arquivo
- Retomada depois de queda de internet ou de energia
- Filas com horário e dias da semana
- Regras automáticas de pasta e fila
- Captura de downloads pelo navegador, com a extensão gratuita
- Busca por nome, site ou data
- Sem anúncios, sem conta e sem telemetria

**Palavras-chave**: `gerenciador de downloads`, `baixar arquivos`, `retomar download`, `acelerador de downloads`,
`fila de downloads`, `código aberto`

## Página em inglês (Estados Unidos)

**Capturas de tela** (`assets/loja/microsoft-en`): `janela.png`, `fila.png`, `regras.png` e `busca.png`

**Short description**:

> Lightweight, free and open source download manager: several connections per file, resume, scheduled queues and browser capture.

**Description**:

> Rusc Downloader is a lightweight, free and open source download manager. Video downloads are optional and depend on three free third-party components (yt-dlp, FFmpeg and Deno), which Rusc only downloads from their official pages if you click "Download components".
>
> FAST AND CRASH-PROOF
> • Up to 32 connections per file.
> • Lost your internet or power? The download continues where it stopped.
> • Link expired? Paste the new one and continue the same file.
>
> ORGANIZED
> • Several queues, with schedules, days of the week and a limit of simultaneous downloads.
> • Rules send each file type or site to the right folder and queue.
> • Search by name, site or date.
> • Sleep, hibernate or shut down the PC when a queue finishes, with 1 minute to cancel.
>
> BROWSER
> • With the free Rusc extension, published in your browser's store, downloads go straight to Rusc. To make this work, Rusc registers itself with the browsers; you can turn it off in the settings.
> • Copied links are offered in the window. Nothing is downloaded without your click.
>
> VIDEO AND AUDIO (OPTIONAL)
> • Paste the page link and choose the quality, or audio only. Download only what you have the right to download.
>
> PLUGINS (OPTIONAL)
> • Small Lua programs add features. They run isolated, with no access to your files. Two are included, turned off, and none is installed without your confirmation.
>
> PRIVACY
> • No ads, no account and no telemetry. The download list stays on your PC only.
>
> Before uninstalling, clear "Browser capture" in the settings, so that Rusc is also removed from the browsers' registry entries.
>
> In English and Brazilian Portuguese. Source code (GPL-3.0): https://github.com/Bacurovisk/rusc-downloader

**Product features**:

- Up to 32 connections per file
- Resumes after losing internet or power
- Queues with schedules and days of the week
- Automatic folder and queue rules
- Browser download capture, with the free extension
- Search by name, site or date
- No ads, no account and no telemetry

**Search terms**: `download manager`, `download accelerator`, `resume downloads`, `download scheduler`,
`download queue`, `open source`

## Permissões restritas

Em **Submission options**, a loja pede uma justificativa para cada uma.

**runFullTrust**:

> Rusc Downloader is a classic Win32 desktop app written in Rust. It needs full trust to write downloads directly to the folder chosen by the user with several connections, to run in the notification area, to talk to its own processes over a local named pipe, and to serve the browser extension through native messaging. It never asks for administrator rights.

**unvirtualizedResources**:

> Used only to make four per-user registry keys visible outside the package, so that browsers can find our native messaging host. Chrome, Edge, Chromium and Firefox look for native messaging hosts only in these keys, and there is no package manifest extension for it:
>
> HKCU\Software\Google\Chrome\NativeMessagingHosts
> HKCU\Software\Microsoft\Edge\NativeMessagingHosts
> HKCU\Software\Chromium\NativeMessagingHosts
> HKCU\Software\Mozilla\NativeMessagingHosts
>
> The manifest excludes only these keys from registry write virtualization (virtualization:ExcludedKeys). Everything else stays virtualized, and file system virtualization is not changed. The app writes a single subkey in each one, "rusc.downloader", whose value is the path of a small JSON file in the app's LocalState folder. The JSON authorizes only our own published extensions. The user can remove the entries at any time by clearing "Browser capture" in the app settings, and the store description tells them to do so before uninstalling. Without this capability, the main feature of the app, taking over browser downloads, cannot work.

## Notas para a certificação

> No account or sign-in is needed.
>
> 1. Open Rusc Downloader from the Start menu. The window opens and an icon appears in the notification area. Closing the window does not stop downloads; to exit, right-click the icon and choose "Sair" / "Exit".
> 2. Paste a direct file link (for example https://github.com/Bacurovisk/rusc-downloader/releases/download/v0.6.0/rusc-downloader-0.6.0-x64.zip) and click "Add".
> 3. Browser capture: with the app installed and opened once, install our extension in Microsoft Edge (https://microsoftedge.microsoft.com/addons/detail/lpmcfpcfpfgjfpclnpebcanplohmamfk) and download any file larger than 1 MB. The download moves to Rusc. If Rusc does not answer, the browser continues the download.
> 4. Video downloads are optional. The third-party components (yt-dlp, FFmpeg, Deno) are downloaded from their official GitHub releases only after the user clicks "Download components", and their published SHA-256 is verified. They are command-line tools kept in the app's data folder and are not started unless the user adds a video.
> 5. The app does not update itself: the self-updater is disabled in the Store package. "Start with Windows" uses the StartupTask declared in the manifest and is off by default.
> 6. Plugins are Lua scripts chosen by the user from a .zip file. They run in a separate process without file or program access, only for the sites they declare, and require confirmation.
