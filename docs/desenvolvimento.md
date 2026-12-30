# Desenvolvimento

Para quem quer entender, compilar ou publicar o Rusc. Antes de enviar código, leia o
[guia de contribuição](../CONTRIBUTING.md).

| Entender | Compilar e testar | Publicar (só o dono do projeto) |
|---|---|---|
| [Arquitetura](#arquitetura) | [Compilar](#compilar) | [Chave das atualizações](#chave-das-atualizações) |
| [Como um download funciona](#como-um-download-funciona) | [Gerar o instalador](#gerar-o-instalador) | [Publicar uma versão](#publicar-uma-versão) |
| [Protocolo IPC](#protocolo-ipc) | [Testar a extensão a partir do código](#testar-a-extensão-a-partir-do-código) | [Chrome Web Store](#publicar-na-chrome-web-store) |
| [Traduções](#traduções) | [Testar no Firefox](#testar-no-firefox) | [Loja do Edge](#publicar-na-loja-do-edge) |
| [Escrever um plugin](../plugins/README.md) | [Testar o pacote da Microsoft Store](#testar-o-pacote-da-microsoft-store) | [Loja da Mozilla](#publicar-na-loja-da-mozilla) |
| | | [Microsoft Store](#publicar-na-microsoft-store) |

## Arquitetura

```
┌────────────┐   named pipe + JSON    ┌──────────────────────────────┐
│  rusc-ui   │ ─────────────────────▶ │          rusc-core           │
│  (Slint)   │ ◀───────────────────── │  fila · motor HTTP · SQLite  │
└────────────┘     eventos/respostas  └──────────────────────────────┘
                                                      ▲ named pipe
┌────────────┐  native messaging  ┌───────────┐       │ (mesmo protocolo)
│  extensão  │ ─────────────────▶ │ rusc-host │ ──────┘
│ navegador  │ ◀───────────────── │  (ponte)  │
└────────────┘   stdin/stdout     └───────────┘
```

O repositório é um workspace Cargo com seis crates, mais a extensão, os plugins oficiais e o instalador:

| Crate | Papel |
|---|---|
| `crates/rusc-ipc` | Protocolo: tipos das mensagens, enquadramento e transporte (named pipe). Também diz se esta cópia veio da Microsoft Store e onde ficam os dados (`app.rs`). |
| `crates/rusc-core` | Núcleo (`rusc-core.exe`): motor de download, filas e agendador, limite de velocidade, estado em SQLite e monitor da área de transferência. |
| `crates/rusc-ui` | Janela (`rusc-ui.exe`): apenas cliente do núcleo; pode ser fechada sem parar os downloads. |
| `crates/rusc-host` | Host de native messaging (`rusc-host.exe`): ponte entre a extensão e o núcleo; inicia o núcleo se ele estiver fechado. |
| `crates/rusc-plugin` | Executor dos plugins (`rusc-plugin.exe`): roda uma função de um plugin, sem arquivos nem rede, e termina. |
| `crates/rusc-i18n` | Textos traduzidos (`lang/*.txt`), usados pelo núcleo, pela bandeja e pela janela. |
| `plugins/` | Plugins oficiais e o [guia para escrever um](../plugins/README.md). |
| `extension/` | Extensão Manifest V3 para Chrome, Edge, Brave e Firefox, a mesma pasta para todos (JavaScript puro, sem build). |
| `installer/` | Instalador (Inno Setup), scripts que o geram e testam, modelos dos manifestos do winget e o pacote da Microsoft Store (`msix`). |
| `assets/` | Ícone dos executáveis e do instalador; em `assets/loja`, textos e imagens para as lojas da extensão e para a Microsoft Store. |

### Como um download funciona

1. O pedido é gravado no SQLite com status `queued`.
2. O servidor é sondado com `GET` + `Range: bytes=0-0` (tamanho, suporte a retomada, nome do arquivo).
3. Se o servidor aceita `Range`, o arquivo `nome.ext.rusc-part` é criado **já no tamanho final**
   e dividido em segmentos; cada conexão grava direto na sua posição do arquivo.
4. A cada ~3 s os dados são sincronizados no disco (`fsync`) e **só depois** o progresso é salvo
   no banco. Se o PC desligar, no máximo alguns segundos são baixados de novo.
5. Nas retomadas, o `If-Range` com o ETag garante que versões diferentes do arquivo não se misturem.
6. No fim, o `.rusc-part` é apenas renomeado (instantâneo) e recebe o Mark-of-the-Web, para o
   Windows/SmartScreen saber que ele veio da internet (veja
   [Segurança dos arquivos baixados](guia.md#segurança-dos-arquivos-baixados)).

O HTTP/2 está desativado de propósito: nele todas as "conexões" seriam multiplexadas numa
só conexão TCP, anulando o ganho do multi-conexão.

### Protocolo IPC

Cada mensagem é um JSON UTF-8 precedido de um `u32` little-endian com o tamanho
(o mesmo formato do native messaging dos navegadores, limite de 64 MiB por mensagem, para caber a lista
inteira de quem nunca a limpa; do host para o Chrome o limite é 1 MiB, e só passam respostas curtas).
No Windows o canal é `\\.\pipe\rusc-downloader` (só clientes locais).

```jsonc
// cliente → núcleo
{"id": 1, "method": "add", "params": {"url": "https://exemplo.com/arquivo.zip"}}
{"id": 4, "method": "add", "params": {"url": "...", "referrer": "...", "cookies": "a=1; b=2",
                                      "user_agent": "Mozilla/5.0 ...", "file_name": "x.zip"}}
{"id": 2, "method": "pause", "params": {"id": 7}}
{"id": 3, "method": "list"}
{"id": 5, "method": "add_queue", "params": {"name": "Noite", "max_concurrent": 2,
  "schedule": {"enabled": true, "start": 60, "stop": 420, "days": 31}}}   // 01:00–07:00, seg a sex
{"id": 6, "method": "move_to_queue", "params": {"id": 7, "queue_id": 2}}
{"id": 8, "method": "set_rules", "params": {"rules": [
  {"kind": "archive", "site": "exemplo.com", "folder": "Compactados", "queue_id": 2}]}}
{"id": 7, "method": "reorder", "params": {"id": 7, "to": "top"}}          // top, up, down, bottom

// núcleo → cliente
{"kind": "response", "id": 2, "data": {"download": { ... }}}
{"kind": "response", "id": 9, "error": "download 99 não encontrado"}
{"kind": "event", "event": {"type": "download_updated", "download": { ... }}}
```

Métodos: `hello`, `add` (com `queue_id` opcional), `list`, `pause`, `resume`, `remove`,
`refresh_url`, `get_settings`, `set_settings`, `list_queues`, `add_queue`, `update_queue`,
`remove_queue`, `start_queue_now`, `list_rules`, `set_rules`, `list_plugins`, `inspect_plugin`, `install_plugin`, `enable_plugin`, `set_plugin_settings`, `remove_plugin`, `get_finish`, `cancel_finish`, `move_to_queue`, `reorder`, `scan`, `get_antivirus`, `get_tools`, `install_tools`,
`update_tools`, `get_app_update`, `check_app_update`, `install_app_update`, `show_window`, `pair_browser`, `shutdown`.
Eventos de fila: `queue_changed` (criada, alterada, abriu ou fechou pelo horário) e `queue_removed`.
`set_rules` troca a lista inteira de regras, na ordem em que são conferidas; `rules_changed` avisa da mudança.
`kind`: `any`, `archive`, `program`, `disk_image`, `video`, `audio`, `document`, `image` ou `other` (com
`extensions`). `folder` e `queue_id` são opcionais, mas a regra precisa de um dos dois; `enabled` começa ligado.
`inspect_plugin` (`path`) lê um plugin sem instalar e devolve o que ele pode fazer e o `hash` do conteúdo;
`install_plugin` e `enable_plugin` exigem esse `hash`, para só rodar o que foi conferido. `plugins_changed` traz a lista.
`on_finish` em `add_queue`/`update_queue` é a ação ao terminar (`nothing`, `sleep`, `hibernate` ou
`shutdown`; sem ele, `nothing`). `finish_changed` traz a contagem regressiva, a cada segundo, ou o erro da
última ação; `cancel_finish` cancela a contagem.
`tools_changed` traz a situação dos componentes de vídeo (o que falta, versões novas,
instalação em andamento, erro).
`app_update_changed` traz o mesmo sobre o próprio Rusc: versão em uso, versão nova, se esta cópia se
atualiza sozinha (`can_install`), andamento e erro. A procura automática é `update_check` em
`get_settings`/`set_settings`.
`add` aceita `video` (`best`, `1080p`, `720p`, `480p` ou `audio`); sem ele, o núcleo decide pelo
link. A qualidade padrão é `video_quality` em `get_settings`/`set_settings`.
`scan` (`id`) verifica um download concluído com o Defender; o resultado vem no campo `scan` do
download (`state`: `scanning`, `clean`, `threat`, `removed` ou `failed`). A verificação automática é
`defender_scan` em `get_settings`/`set_settings`. `get_antivirus` diz se outro antivírus está no
lugar do Defender (`replacing_defender`).
`clipboard_offer` (`url`, `file_name`, `video`) pede à janela para oferecer um link copiado; a opção é
`clipboard_monitor` em `get_settings`/`set_settings`. `browser_capture` liga a [conexão local](#conexão-local-da-extensão)
e só vale na cópia da Microsoft Store. `pair_browser` (`key`, `browser`) pergunta ao usuário se aquela extensão pode se conectar. O idioma é `language` (vazio = o do Windows).
Horários em minutos desde a meia-noite; `days` usa um bit por dia (bit 0 = segunda ... bit 6 = domingo). Os tipos completos estão em
[`crates/rusc-ipc/src/protocol.rs`](../crates/rusc-ipc/src/protocol.rs).
Vindo do navegador (pelo `rusc-host` ou pela conexão local) só passam `hello`, `add` e `show_window`.

### Conexão local da extensão

O pacote da Microsoft Store não consegue se registrar nos navegadores para o native messaging: o que ele grava no
registro só ele enxerga, e a permissão que mudaria isso (`unvirtualizedResources`) foi negada. Nele, a extensão fala
direto com o núcleo por HTTP em `127.0.0.1` ([`local.rs`](../crates/rusc-core/src/local.rs) e
[`local.js`](../extension/local.js)). As outras cópias não abrem porta.

1. **Conectar**: a extensão sorteia uma chave de 128 bits e abre `rusc://pair?key=...&browser=...`. O link é declarado
   no pacote; o Windows o entrega ao Rusc, que pergunta ao usuário. A chave não passa pela porta, e a porta (a
   primeira livre de 47600 a 47603) só abre com algum navegador conectado e a captura ligada.
2. **`POST /hello`** `{key_id, nonce}` → `{nonce, proof}`: o Rusc prova que tem a chave e dá um número de uso único,
   que vale 30 segundos. A extensão só manda o pedido a quem provar.
3. **`POST /call`** `{key_id, nonce, payload, mac}`: `payload` é o mesmo JSON do protocolo acima, em texto, e a
   resposta também é a mesma.

`proof` e `mac` são HMAC-SHA256 de cada parte precedida do tamanho (u32 big-endian): `"server"`, número da extensão,
número do Rusc e porta; `"client"`, número do Rusc, `payload` e porta. `key_id` são os 8 primeiros bytes do HMAC de
`"id"`. O Rusc recusa também `Host` diferente de `127.0.0.1:<porta>`, `Origin` que não seja da extensão, outros
métodos e corpos acima de 1 MiB.

A extensão sempre tenta antes o native messaging, então a mesma versão serve às duas cópias do Rusc.

### Traduções

No código, o texto em português é a própria chave: `t!("...")` no Rust e `T.t("...")` no Slint. A tradução
fica em [`crates/rusc-i18n/lang/en.txt`](../crates/rusc-i18n/lang/en.txt) e, na extensão, em `extension/_locales`.
Os testes acusam texto sem tradução, tradução sem uso e `{marcador}` diferente. Os erros já gravados na lista
ficam no idioma em que aconteceram; o log e a saída do `rusc-host.exe` no console são só em português. O
formato dos arquivos de idioma foi inspirado no
[BatteryHub](https://github.com/ferloom/Wireless-Device-Battery-Monitor).

## Compilar

Requisitos (Windows 10 1809+ x64):

1. [Rust via rustup](https://rustup.rs/). A versão exata é instalada automaticamente pelo
   `rust-toolchain.toml`.
2. [Build Tools do Visual Studio](https://visualstudio.microsoft.com/visual-cpp-build-tools/)
   com a carga "Desenvolvimento para desktop com C++" (MSVC + Windows SDK).

```powershell
cargo build --workspace            # compila tudo (debug)
cargo test --workspace             # testes
cargo clippy --workspace --all-targets -- -D warnings
cargo build --workspace --release  # executáveis em target\release
```

Para rodar em desenvolvimento:

```powershell
# terminal 1: o núcleo, com log no console
$env:RUST_LOG="debug"; cargo run -p rusc-core

# terminal 2: a janela
cargo run -p rusc-ui
```

Se o núcleo não estiver rodando, a janela tenta iniciá-lo sozinha (`rusc-core.exe` na mesma pasta).
O banco fica em `%LOCALAPPDATA%\Rusc Downloader\rusc.db` (mude com `RUSC_DATA_DIR`).
É o mesmo banco do Rusc instalado: para testar uma compilação sem mexer nele, use outra pasta em `RUSC_DATA_DIR`.

### Gerar o instalador

Com o Inno Setup 6.3 ou mais novo (`winget install JRSoftware.InnoSetup`):

```powershell
powershell -ExecutionPolicy Bypass -File .\installer\build.ps1
```

O `-ExecutionPolicy Bypass` vale só para esse comando: o Windows vem com a execução de scripts desligada
("a execução de scripts foi desabilitada neste sistema") e, assim, não é preciso mudar isso no PC.

Tudo sai em `dist\`: o instalador, o zip portátil, o manifesto do Scoop, os do winget, os pacotes
da extensão para as lojas (`dist\firefox` e `dist\chrome`), os da Microsoft Store (`dist\msix`, feitos com o
Windows SDK) e o `SHA256SUMS`. Os executáveis são compilados sem depender do Visual C++ Redistributable.

O CI roda o mesmo script a cada push e depois o `installer\test.ps1`, que instala, atualiza com o
programa aberto e desinstala numa máquina limpa, conferindo arquivos, registro e processos. O
resultado fica para baixar na página da execução. **Não rode o `test.ps1` no PC em que você usa o
Rusc**: ele termina desinstalando o programa.

**Builds reproduzíveis**: a versão do Rust é fixa, as dependências vêm do `Cargo.lock`, e as datas e os
caminhos locais ficam fora dos arquivos (todos levam a data do commit). Compilar o mesmo commit com as
mesmas versões do Visual Studio e do Inno Setup deve dar os mesmos hashes; versões diferentes dessas
ferramentas mudam o resultado.

### Testar o pacote da Microsoft Store

`dist\msix\rusc-downloader-<versão>-teste.msix` não tem assinatura e se instala no Windows 11 com outro nome,
**Rusc Downloader (teste)**. Feche antes o Rusc que estiver aberto (as duas cópias usam o mesmo canal) e, num
PowerShell **como administrador**:

```powershell
Add-AppxPackage -AllowUnsigned .\dist\msix\rusc-downloader-0.7.0-teste.msix
```

Abra-o pelo menu Iniciar. Se a outra cópia do Rusc estiver instalada, rode antes o `rusc-host.exe --uninstall` dela:
com o registro presente, a extensão usa o native messaging e abre a cópia errada. Depois
[conecte o navegador](extensao.md#conectar-ao-rusc-da-microsoft-store).

Para voltar, desinstale o pacote como qualquer aplicativo e rode o `rusc-host.exe --install` da cópia que você usa.

## Testar a extensão

### Testar a extensão a partir do código

1. Compile tudo (os três executáveis precisam ficar na mesma pasta):

   ```powershell
   cargo build --workspace --release
   ```

2. Registre o host para Chrome, Edge, Chromium e Firefox (só `HKCU`, não precisa de administrador):

   ```powershell
   .\target\release\rusc-host.exe --install
   ```

   Isso grava `%LOCALAPPDATA%\Rusc Downloader\rusc.downloader.json` (com o caminho do
   `rusc-host.exe`), o `rusc.downloader.firefox.json` ao lado dele e as chaves `HKCU\Software\Google\Chrome\NativeMessagingHosts\rusc.downloader`,
   `HKCU\Software\Microsoft\Edge\NativeMessagingHosts\rusc.downloader`,
   `HKCU\Software\Mozilla\NativeMessagingHosts\rusc.downloader` e a do Chromium.
   Rode de novo se mover a pasta. Para desfazer: `rusc-host.exe --uninstall`.
   Só um registro vale por vez: instalar o Rusc faz o navegador voltar a usar a versão instalada.

3. Carregue a pasta `extension` do repositório, como em [Carregar pela pasta](extensao.md#carregar-pela-pasta).

4. Teste:
   - Clique no ícone da extensão: deve aparecer **Conectado ao Rusc 0.7.0** (se o núcleo estava
     fechado, ele é iniciado e aparece na bandeja).
   - Baixe um arquivo grande (> 1 MB): ele deve sumir do navegador e aparecer na janela do Rusc.
   - Clique com o botão direito num link → **Baixar com Rusc**.
   - Segure **Alt** e clique num link de download: ele fica com o navegador.
   - Fallback: rode `rusc-host.exe --uninstall`, recarregue a extensão e baixe algo: o
     download continua no navegador e o ícone mostra `!`. Depois rode `--install` de novo.

Depuração: em `chrome://extensions` (ou `edge://extensions`), clique em **service worker** na
extensão para ver o console. Testes: `node --test extension/test/rules.test.mjs extension/test/local.test.mjs`.

### Testar no Firefox

Para usar no dia a dia, [instale pela loja](extensao.md#instalar-a-extensão). O Firefox comum só instala de vez extensões
assinadas pela Mozilla; para testar mudanças no código, a pasta pode ser carregada até o Firefox ser fechado:

1. Registre o host. O instalador faz isso a partir da 0.3.0; pelo código, compile e
   rode `.\target\release\rusc-host.exe --install`.
2. Abra `about:debugging#/runtime/this-firefox` e clique em **Carregar extensão temporária...**.
3. Escolha o arquivo `manifest.json` da pasta `extension`.
4. Clique no ícone da extensão (no botão de peça de quebra-cabeça): deve aparecer **Conectado ao Rusc**.

O console fica no botão **Inspecionar**, na mesma página.

## Publicar

### Chave das atualizações

O Rusc só instala uma versão nova se o instalador estiver assinado com a chave deste projeto (formato
[minisign](https://jedisct1.github.io/minisign/)). Ela é criada **uma única vez**, com o Node.js instalado:

```powershell
powershell -ExecutionPolicy Bypass -File .\installer\new-key.ps1
```

O script pede uma senha, grava a chave pública em `crates\rusc-core\update.pub` (vai no commit) e a
privada em `%USERPROFILE%\.rusc\update.key`, fora do repositório. Depois crie, em *Settings → Secrets
and variables → Actions*, os segredos `UPDATE_KEY` (o conteúdo do arquivo) e `UPDATE_KEY_PASSWORD`.

**Guarde uma cópia da chave privada e da senha.** Sem elas, os Rusc já instalados não aceitam mais
atualizações e cada pessoa precisa instalar a versão nova à mão. Um build sem a chave pública funciona
normalmente, mas só avisa que há versão nova.

### Publicar uma versão

Na primeira vez, crie antes a [chave das atualizações](#chave-das-atualizações): sem ela o fluxo para
logo no começo.

1. Ajuste a versão no `Cargo.toml` (`[workspace.package]`) e no `extension/manifest.json` (o script
   recusa se forem diferentes), rode `cargo check` para atualizar o `Cargo.lock` e faça o commit.
2. Crie e envie a tag: `git tag v0.7.0` e `git push origin v0.7.0`.
3. O fluxo `release.yml` compila, testa, assina o instalador (`.minisig`) e cria um **rascunho** em
   *Releases*. Revise e clique em **Publish release**. A partir daí os Rusc instalados passam a oferecer
   a versão nova, e o Scoop já a instala. Não apague o `.minisig`: sem ele a atualização é recusada.
4. winget: baixe o artefato `winget` da página da execução do fluxo, extraia numa pasta e envie:

   ```powershell
   winget validate --manifest .\winget
   wingetcreate submit --prtitle "Update: Bacurovisk.RuscDownloader to 0.7.0" .\winget
   ```

   O `wingetcreate` (`winget install wingetcreate`) abre o pedido no repositório da Microsoft com a sua
   conta do GitHub. Troque o número no título a cada versão.

5. Se a extensão mudou: envie os zips de `dist\firefox` e `dist\chrome` às lojas (veja
   [Publicar na loja da Mozilla](#publicar-na-loja-da-mozilla) e
   [Publicar na Chrome Web Store](#publicar-na-chrome-web-store)). Eles também vêm no artefato
   `rusc-downloader-windows-x64` da página da execução do CI.

O repositório precisa estar **público**: num repositório privado, ninguém consegue baixar os arquivos,
e o winget e o Scoop não funcionam.

### Publicar na Chrome Web Store

Só o dono do projeto precisa disto. A loja atende Chrome e Brave; o Edge tem a
[loja dele](#publicar-na-loja-do-edge).

1. Gere o pacote com o `installer\build.ps1`: ele sai em
   `dist\chrome\rusc-downloader-<versão>-chrome-edge.zip`, sem o campo `key` do `manifest.json` (é a loja que
   define o ID) e sem os campos que só o Firefox usa.
2. No [painel](https://chrome.google.com/webstore/devconsole), abra o item **Rusc Downloader** (ID
   `nolnkpgjmjgjnlchkjglelpeffgcedak`, já autorizado no `rusc-host` a partir da 0.3.0) e envie o zip na aba
   do pacote.
3. Publique antes o Rusc 0.3.0 ou mais novo: com a 0.2.0, a extensão da loja aparece como desconectada.
4. Preencha o formulário com os textos de [`assets/loja/chrome.md`](../assets/loja/chrome.md) e envie para revisão.

Para atualizar a extensão já publicada: na aba **Pacote** do item, envie o zip novo, com um número de versão
maior, e mande para revisão. A versão anterior continua na loja até a nova ser aprovada. Para trocar um pacote que
ainda está **em análise**, cancele antes a revisão no menu ⋮ da página do item (**Cancelar revisão**); ela recomeça.

A página da loja tem descrição e capturas próprias para cada idioma do pacote, escolhido no topo da página do item.

### Publicar na loja do Edge

O zip é o mesmo do Chrome: envie-o no [Partner Center](https://partner.microsoft.com/dashboard/microsoftedge/).
O formulário aceita os mesmos textos de [`assets/loja/chrome.md`](../assets/loja/chrome.md). O ID lá é outro
(**CRX ID** `lpmcfpcfpfgjfpclnpebcanplohmamfk`), autorizado no `rusc-host` a partir da 0.3.1: publique antes essa
versão do Rusc, ou uma mais nova.

Para atualizar a extensão já publicada, envie o zip novo, com um número de versão maior, e clique em **Publish**.
Para trocar o pacote durante a análise, use antes **Cancel submission** na visão geral da extensão: a análise
recomeça.

A loja só oferece a página nos idiomas que o pacote declara, nas pastas de `extension/_locales` (português e
inglês). São as mesmas pastas que traduzem a interface da extensão, que segue o idioma do navegador.
Cada idioma do pacote precisa de descrição e logotipo; a descrição curta vem do próprio pacote.

### Publicar na loja da Mozilla

Só o dono do projeto precisa disto, com uma conta em [addons.mozilla.org](https://addons.mozilla.org/developers/):

1. Gere o pacote com o `installer\build.ps1`: ele sai em `dist\firefox\rusc-downloader-<versão>-firefox.zip`.
2. No painel da Mozilla, abra o **Rusc Downloader** e envie esse zip como versão nova da extensão já publicada
   (não como extensão nova). A Mozilla recusa versão repetida, mesmo a que foi
   excluída, então cada envio precisa de um número maior.
   Depois da publicação, o Firefox atualiza a extensão sozinho.
3. Quando perguntarem pelo código-fonte, responda que não há código gerado nem minificado.

O ID `rusc-downloader@bacurovisk.github.io`, no `manifest.json`, é o que o `rusc-host` autoriza: não o
mude depois de publicar.

### Publicar na Microsoft Store

Só o dono do projeto precisa disto. A conta é aberta de graça, como **desenvolvedor individual**, em
[storedeveloper.microsoft.com](https://storedeveloper.microsoft.com/), com documento e selfie.

**Uma vez só:**

1. No [Partner Center](https://partner.microsoft.com/dashboard/apps-and-games/overview), crie um produto do tipo
   **MSIX or PWA app** e reserve o nome **Rusc Downloader**. A reserva vence se nada for enviado em 3 meses.
2. Na página de identidade do produto (**Product identity**), copie três valores para o
   [`installer/msix/identity.json`](../installer/msix/identity.json), exatamente como aparecem:
   `Package/Identity/Name` em `name`, `Package/Identity/Publisher` em `publisher` e
   `Package/Properties/PublisherDisplayName` em `publisherName`. Não são segredos: vão dentro de todo pacote publicado.

**A cada versão:**

1. Rode o `installer\build.ps1`, ou baixe o artefato `rusc-downloader-windows-x64` da página da execução do CI. O
   pacote é o `dist\msix\rusc-downloader-<versão>-store.msix`; quem o assina é a loja.
2. Se a extensão também mudou, espere a versão nova dela aparecer na loja do Edge: o revisor a instala por lá.
3. No Partner Center, crie um envio, troque o pacote e preencha com os textos de
   [`assets/loja/microsoft.md`](../assets/loja/microsoft.md).

A loja não aceita versão que comece com 0 e reserva o quarto número. Por isso o script soma 1 ao primeiro: a 0.6.0
vira 1.6.0.0. O `-teste.msix` não serve para enviar.
