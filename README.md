# Rusc Downloader

Gerenciador de downloads **open source e 100% gratuito** para Windows, escrito em Rust.
Leve no uso de memória, com interface simples e direta.

> Status: **v0.5.0**, com busca na lista e download de vídeos e fotos das redes sociais.

## Instalar

Windows 10 1809 ou mais novo, 64 bits. Não precisa de administrador nem de nada instalado antes.

- **Instalador**: baixe `rusc-downloader-<versão>-setup-x64.exe` na
  [página de lançamentos](https://github.com/Bacurovisk/rusc-downloader/releases) e abra.
- **winget** (depois que o pacote for aceito no repositório da Microsoft):
  `winget install Bacurovisk.RuscDownloader`
- **Scoop**:
  `scoop install https://github.com/Bacurovisk/rusc-downloader/releases/latest/download/rusc-downloader.json`
- **Portátil**: extraia `rusc-downloader-<versão>-x64.zip` numa pasta e abra `rusc-core.exe --open`.

Os executáveis ainda **não têm assinatura digital**, então o SmartScreen pode mostrar "O Windows
protegeu o computador" na primeira vez: clique em **Mais informações** e em **Executar assim mesmo**.
Para conferir o arquivo antes, compare o resultado de `Get-FileHash arquivo.exe` com o `SHA256SUMS` do
lançamento, ou confirme que ele saiu do código deste repositório:
`gh attestation verify arquivo.exe -R Bacurovisk/rusc-downloader`.

O que o instalador faz:

- Copia o programa para `%LOCALAPPDATA%\Programs\Rusc Downloader`, cria o atalho no menu Iniciar (na
  área de trabalho, se você marcar) e registra a captura pelo navegador. Tudo só para o seu usuário.
- **Atualizar** é pela própria janela (veja [Atualizações do Rusc](#atualizações-do-rusc)) ou
  instalando por cima, com o Rusc aberto mesmo: ele salva o progresso, fecha, é trocado e volta. A
  lista, as filas e as configurações continuam. A 0.1.0 ainda não se atualiza pela janela: dela para a
  seguinte, instale por cima.
- **Desinstalar** (Configurações do Windows → Aplicativos) remove o programa, os atalhos, o início com
  o Windows e o registro nos navegadores, e pergunta se deve apagar também a lista, as configurações,
  os plugins e os componentes de vídeo. Os arquivos que você baixou nunca são apagados.

Para o Rusc capturar os downloads do navegador, instale também a extensão:

- **Chrome e Brave**: [Chrome Web Store](https://chromewebstore.google.com/detail/rusc-downloader/nolnkpgjmjgjnlchkjglelpeffgcedak)
- **Edge**: [Complementos do Edge](https://microsoftedge.microsoft.com/addons/detail/lpmcfpcfpfgjfpclnpebcanplohmamfk)
- **Firefox**: [Firefox Add-ons](https://addons.mozilla.org/addon/rusc-downloader/)

Os detalhes estão em [Instalar a extensão](#instalar-a-extensão).

## Objetivos

- Baixo uso de RAM: o núcleo roda em segundo plano e a janela só abre quando você precisa.
- Downloads rápidos e confiáveis: várias conexões por arquivo, retomada após queda de rede ou do PC.
- Recursos que o usuário de Windows espera: captura pelo navegador, filas, agendador,
  limite de velocidade, área de transferência e vídeo.

### O que já funciona (MVP)

| Recurso | Situação |
|---|---|
| Download HTTP/HTTPS multi-conexão (até 32 por arquivo) | ✅ |
| Retomada (pausa, queda de rede, fechamento do programa) | ✅ |
| Gravação direta em arquivo pré-alocado, sem "montar" partes no final | ✅ |
| Estado à prova de crash (SQLite em modo WAL) | ✅ |
| Várias filas, cada uma com seu limite de downloads simultâneos (e um limite total opcional); mover entre filas e reordenar | ✅ |
| Agendador por fila (horário de início e fim, dias da semana, "Iniciar agora") | ✅ |
| Ação ao terminar uma fila: suspender, hibernar ou desligar o PC, com 1 minuto para cancelar | ✅ |
| Regras automáticas: o tipo do arquivo e o site escolhem a subpasta e a fila | ✅ |
| Plugins em Lua (experimental), isolados e com permissões que você confere antes de ligar | ✅ |
| Limite global de velocidade | ✅ |
| "Atualizar link" para retomar links expirados | ✅ |
| Mark-of-the-Web nos arquivos baixados, pela API oficial do Windows (`IAttachmentExecute`) | ✅ |
| Verificação com o Microsoft Defender: automática ao concluir (opcional) ou avulsa, com o resultado na lista | ✅ |
| Janela básica (Slint), com "Abrir" e "Abrir pasta" nos downloads concluídos | ✅ |
| Busca na lista (lupa ou Ctrl+F): por nome, site, data ou mês, mesmo com milhares de downloads | ✅ |
| Arquivo apagado da pasta aparece riscado na lista, com a opção de remover | ✅ |
| Ícone na bandeja (abrir janela, pausar/retomar tudo, sair; iniciar com o Windows opcional) | ✅ |
| Captura pelo navegador: extensão para Chrome, Edge, Brave e Firefox (MV3 + native messaging), sem hooks nem DLL | ✅ |
| Área de transferência: link de arquivo ou de vídeo copiado é oferecido na janela (sem polling; liga/desliga) | ✅ |
| Instalador por usuário, sem administrador, com atualização por cima e desinstalação limpa | ✅ |
| Atualização pela janela, com a assinatura do instalador conferida (nada é baixado sem o clique) | ✅ |
| Vídeos com o `yt-dlp` (programa externo): qualidade padrão ou escolhida ao adicionar, só áudio em MP3 | ✅ |
| Fotos de posts do Instagram, Facebook, X, TikTok e Pinterest (post com vários itens vira uma pasta) | ✅ |

### Planejado (v0.2+)

- Vídeos: listas de reprodução inteiras e sites que exigem login
- Assinatura digital do Windows no instalador (para o SmartScreen)

Fora de escopo: limitações do próprio servidor ou da sua banda (não dá para resolver por software).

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

O repositório é um workspace Cargo com cinco crates, mais a extensão, os plugins oficiais e o instalador:

| Crate | Papel |
|---|---|
| `crates/rusc-ipc` | Protocolo: tipos das mensagens, enquadramento e transporte (named pipe). |
| `crates/rusc-core` | Núcleo (`rusc-core.exe`): motor de download, filas e agendador, limite de velocidade, estado em SQLite e monitor da área de transferência. |
| `crates/rusc-ui` | Janela (`rusc-ui.exe`): apenas cliente do núcleo; pode ser fechada sem parar os downloads. |
| `crates/rusc-host` | Host de native messaging (`rusc-host.exe`): ponte entre a extensão e o núcleo; inicia o núcleo se ele estiver fechado. |
| `crates/rusc-plugin` | Executor dos plugins (`rusc-plugin.exe`): roda uma função de um plugin, sem arquivos nem rede, e termina. |
| `plugins/` | Plugins oficiais e o [guia para escrever um](plugins/README.md). |
| `extension/` | Extensão Manifest V3 para Chrome, Edge, Brave e Firefox, a mesma pasta para todos (JavaScript puro, sem build). |
| `installer/` | Instalador (Inno Setup), scripts que o geram e testam, e modelos dos manifestos do winget. |
| `assets/` | Ícone dos executáveis e do instalador; em `assets/loja`, textos e imagem para a Chrome Web Store. |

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
   [Segurança dos arquivos baixados](#segurança-dos-arquivos-baixados)).

O HTTP/2 está desativado de propósito: nele todas as "conexões" seriam multiplexadas numa
só conexão TCP, anulando o ganho do multi-conexão.

### Filas e agendador

- Sempre existe a fila **Principal** (não pode ser excluída). Você pode criar outras, cada uma com
  o seu limite de downloads ao mesmo tempo (1 a 20).
- Dentro de cada fila os downloads começam na ordem em que foram adicionados. Quem espera mostra a
  vez (**1º na fila**, **2º na fila**...); a vez e a fila de cada um podem ser trocadas a qualquer
  momento. A lista da janela é só exibição (mais novos no topo) e não muda essa ordem.
- Uma fila pode ter **horário**: início, fim e dias da semana (hora local do Windows). Fora do
  horário ela não inicia downloads; quando o horário acaba, os que estavam baixando voltam a
  aguardar (com o progresso salvo) e continuam no próximo horário.
  - Fim antes do início atravessa a meia-noite (ex.: 23:00–06:00; o dia marcado é o do início).
  - Início igual ao fim = 24 horas a partir do início.
- **Iniciar agora** abre uma fila agendada fora do horário; vale até o próximo início ou fim do horário.
- O núcleo dorme até o próximo início ou fim de horário e acorda exatamente nele (sem
  ficar verificando de tempos em tempos); editar uma fila recalcula na hora. Por segurança
  (mudança do relógio, PC voltando da suspensão) ele confere de novo no máximo a cada 5 minutos. Filas, ordem e horários ficam no SQLite
  (schema v7; bancos antigos são migrados sozinhos e tudo vai para a Principal, com o limite que
  já estava configurado). A migração é tudo ou nada, e abrir uma versão antiga do Rusc num banco mais
  novo não atrapalha a próxima atualização.
- **Limite total** (opcional): máximo de downloads ao mesmo tempo somando todas as filas
  (`max_total` nas configurações; `0` = sem limite, o padrão). Vale junto com o limite de cada
  fila; quando ele aperta, entra primeiro quem foi adicionado antes (ou teve a vez adiantada). Baixar o limite não
  interrompe quem já está baixando, só segura os próximos.
- `max_concurrent` das configurações continua existindo e é o limite da fila Principal.

### Ação ao terminar uma fila

Cada fila pode **suspender**, **hibernar** ou **desligar** o PC quando os downloads dela acabam. Vem
desligado; escolha em **Editar fila** → **Ao terminar a fila**. A escolha fica salva e vale toda vez que a
fila terminar; o rodapé da janela lembra quais filas têm uma ação.

- **Antes de agir há um aviso de 1 minuto.** A janela abre sozinha, fica por cima dos outros programas e
  mostra a contagem com o botão **Cancelar**. Fechar a janela também cancela, e um download novo que
  comece nesse minuto interrompe a contagem até ele acabar.
- **A fila terminou** quando concluiu algum download e não tem mais nada baixando nem esperando. Os que
  falharam não seguram a ação, mas uma fila em que tudo falhou não age. Se o horário da fila acabar com
  downloads esperando, ela ainda não terminou.
- O Rusc espera também o que as **outras filas** estiverem baixando e as verificações com o Defender. Se
  duas filas terminam juntas, vale a ação mais forte (desligar, depois hibernar, depois suspender).
- Pausar ou remover um download que estava baixando ou esperando não dispara a ação: há alguém usando o PC.
- **Nada é fechado à força.** Se um programa tiver trabalho não salvo, o Windows mostra "Este aplicativo
  está impedindo o desligamento" e espera por você.
- Hibernar exige a hibernação ativada no Windows (`powercfg /hibernate on`). Se a ação falhar, a janela
  mostra o motivo.
- Em PCs com o modo de espera moderno (S0, comum em notebooks), suspender é desligar a tela: o próprio
  Windows entra em espera em seguida.

### Regras automáticas

Uma regra diz para onde vai cada tipo de download, sem escolher a cada vez. Exemplos: *compactados vão
para a subpasta Compactados*; *tudo de exemplo.com entra na fila Noite*. Crie em **Configurações** →
**Regras automáticas** → **Editar regras**.

- **Condição**: tipo de arquivo (compactados, programas, imagens de disco, vídeos, áudio, documentos,
  fotos e imagens, ou as extensões que você escrever) e site. O site inclui os subdomínios e vale também
  para a página de onde o download saiu, quando o navegador a informa.
- **Resultado**: uma subpasta da pasta de downloads (pode ter níveis, como `Vídeos\Aulas`; é criada
  quando precisa), uma fila, ou as duas. Não dá para sair da pasta de downloads.
- **Vale a primeira regra ligada que combinar**, de cima para baixo. As setas mudam a ordem.
- **O que você escolhe à mão vale mais.** Se o rodapé mostra uma fila, e não "Todas as filas", o que for
  adicionado pela janela entra nela, mas a subpasta da regra continua valendo. Mover um download de fila
  também vale mais que a regra.
- Muitos links não dizem o nome do arquivo. Nesse caso a regra decide quando o servidor responde, antes de
  o arquivo ser criado; se a fila for outra, o download vai para o fim dela e espera a vez.
- Vídeos do `yt-dlp` combinam com **Vídeos**, ou com **Áudio** quando se pede só o áudio.
- Criar ou mudar uma regra não mexe nos arquivos já baixados nem nos downloads já iniciados.
- Excluir uma fila faz as regras dela apontarem para a Principal.

### Plugins (experimental)

Um plugin é um pequeno programa em Lua que acrescenta algo ao Rusc. Dois vêm junto, desinstalados:

- **Versão mais nova do GitHub**: cole a página de um projeto (`https://github.com/dono/projeto`) e ele
  baixa o arquivo para Windows de 64 bits da última versão publicada.
- **Aviso no Telegram**: manda uma mensagem quando um download termina. Precisa de um bot seu; as
  instruções estão no começo do [`main.lua`](plugins/telegram/main.lua) dele.

Para instalar, abra **Configurações** → **Plugins** → **Gerenciar plugins** → **Instalar plugin** e escolha o
`.zip`. Os dois oficiais estão na pasta `plugins` do programa, onde a janela de escolha já abre. O Rusc mostra
os sites que o plugin acessa e o que ele fica sabendo, e só instala depois do seu clique.

| O plugin pode | O plugin não pode |
|---|---|
| Ver os links que você adiciona dos sites que ele declarou, e trocá-los | Ver links de outros sites, cookies ou senhas |
| Pedir ao Rusc páginas desses sites | Acessar outros endereços, o seu PC ou a sua rede local |
| Saber nome, tamanho e site dos downloads concluídos, se declarar isso | Ler, abrir, criar ou apagar arquivos, ou escolher a pasta |
| Guardar as opções que você preencher para ele | Rodar programas ou mudar as configurações do Rusc |

- **Só roda o que você aprovou.** Se os arquivos do plugin mudarem, ele para de rodar e pede a sua aprovação
  de novo. Plugins não se atualizam sozinhos.
- **Um plugin não derruba um download.** Cada chamada roda num processo separado (`rusc-plugin.exe`), com
  limite de tempo (30 s, 5 s deles de processamento) e de memória (32 MB). Se falhar, o download segue com o link original e o
  erro aparece na tela de plugins.
- Links vindos do navegador com o nome do arquivo já definido e vídeos do `yt-dlp` não passam pelos plugins.
- As opções, como o token do Telegram, ficam sem criptografia no banco do Rusc, no seu usuário do Windows.
- A extensão do navegador não instala nem roda plugins.
- Só instale plugins de quem você confia: um plugin pode enviar aos sites dele o que fica sabendo, e trocar um
  link por outro arquivo.

Ficam em `%LOCALAPPDATA%\Rusc Downloader\plugins`. Para criar o seu, veja o [guia](plugins/README.md).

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
`update_tools`, `get_app_update`, `check_app_update`, `install_app_update`, `show_window`, `shutdown`.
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
`clipboard_monitor` em `get_settings`/`set_settings`.
Horários em minutos desde a meia-noite; `days` usa um bit por dia (bit 0 = segunda ... bit 6 = domingo). Os tipos completos estão em
[`crates/rusc-ipc/src/protocol.rs`](crates/rusc-ipc/src/protocol.rs).
Pelo `rusc-host` (ou seja, vindo do navegador) só passam `hello`, `add` e `show_window`.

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
da extensão para as lojas (`dist\firefox` e `dist\chrome`) e o `SHA256SUMS`. Os executáveis são compilados sem depender do Visual C++ Redistributable.

O CI roda o mesmo script a cada push e depois o `installer\test.ps1`, que instala, atualiza com o
programa aberto e desinstala numa máquina limpa, conferindo arquivos, registro e processos. O
resultado fica para baixar na página da execução. **Não rode o `test.ps1` no PC em que você usa o
Rusc**: ele termina desinstalando o programa.

**Builds reproduzíveis**: a versão do Rust é fixa, as dependências vêm do `Cargo.lock`, e as datas e os
caminhos locais ficam fora dos arquivos (todos levam a data do commit). Compilar o mesmo commit com as
mesmas versões do Visual Studio e do Inno Setup deve dar os mesmos hashes; versões diferentes dessas
ferramentas mudam o resultado.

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
2. Crie e envie a tag: `git tag v0.5.0` e `git push origin v0.5.0`.
3. O fluxo `release.yml` compila, testa, assina o instalador (`.minisig`) e cria um **rascunho** em
   *Releases*. Revise e clique em **Publish release**. A partir daí os Rusc instalados passam a oferecer
   a versão nova, e o Scoop já a instala. Não apague o `.minisig`: sem ele a atualização é recusada.
4. winget: baixe o artefato `winget` da página da execução do fluxo, extraia numa pasta e envie:

   ```powershell
   winget validate --manifest .\winget
   wingetcreate submit --prtitle "Update: Bacurovisk.RuscDownloader to 0.5.0" .\winget
   ```

   O `wingetcreate` (`winget install wingetcreate`) abre o pedido no repositório da Microsoft com a sua
   conta do GitHub. Troque o número no título a cada versão.

5. Se a extensão mudou: envie os zips de `dist\firefox` e `dist\chrome` às lojas (veja
   [Publicar na loja da Mozilla](#publicar-na-loja-da-mozilla) e
   [Publicar na Chrome Web Store](#publicar-na-chrome-web-store)). Eles também vêm no artefato
   `rusc-downloader-windows-x64` da página da execução do CI.

O repositório precisa estar **público**: num repositório privado, ninguém consegue baixar os arquivos,
e o winget e o Scoop não funcionam.

### Bandeja do sistema

O núcleo mostra um ícone na área de notificação. Clique duplo abre a janela (ou traz para a
frente a que já está aberta); o botão direito tem **Abrir janela**, **Pausar tudo**,
**Retomar tudo**, **Iniciar com o Windows** (desligado por padrão; grava em
`HKCU\...\CurrentVersion\Run`) e **Sair**, que encerra o núcleo e fecha a janela.

Só existe um núcleo por usuário: abrir `rusc-core.exe` de novo apenas mostra a janela.
Opções: `rusc-core.exe --open` inicia já com a janela aberta (é o que o atalho do menu Iniciar usa) e
`rusc-core.exe --quit` encerra o núcleo que está rodando e espera ele terminar.
No build de release o núcleo não abre console; o log vai para
`%LOCALAPPDATA%\Rusc Downloader\rusc-core.log`.

### Atualizações do Rusc

> **O Rusc não abre depois de atualizar para a 0.3.0 ou a 0.3.1?** Se o log mostra
> `duplicate column name: on_finish`, instale a 0.3.2 (ou mais nova) por cima: ela abre o mesmo banco, com a
> lista e as filas. Acontece com quem abriu uma versão até a 0.2.0 depois de já ter usado uma mais nova.

O Rusc procura versões novas dele mesmo 10 segundos depois de abrir e, com ele aberto, a cada 24 horas
(sem internet, tenta de novo em 1 hora). É só uma consulta à página de lançamentos no GitHub. Havendo
versão nova, a janela mostra uma faixa:

- **Atualizar** baixa o instalador, confere a assinatura e o abre. O Rusc salva o progresso, fecha, é
  atualizado e volta com a janela aberta; os downloads em andamento voltam para a fila. Se a
  assinatura não conferir, o arquivo é apagado e nada é instalado.
- **Agora não** esconde a faixa até a janela ser aberta de novo.

Nas configurações, **Procurar atualizações** verifica na hora e **Avisar quando houver versão nova do
Rusc** desliga a procura automática.

Quem usa o zip ou o Scoop recebe só o aviso, com **Abrir página**: o instalador criaria uma segunda
cópia. No Scoop, feche o Rusc na bandeja e use `scoop update rusc-downloader`.

A extensão instalada pela loja é atualizada pelo próprio navegador. Se você a carregou pela pasta,
recarregue-a depois de atualizar o Rusc (veja [Carregar pela pasta](#carregar-pela-pasta)).

### Vídeos (yt-dlp)

Cole o link da página do vídeo e clique em **Adicionar**. O vídeo entra na fila como qualquer
download: respeita filas, horários e limites de simultâneos, mostra o progresso na lista e pode
ser pausado e retomado.

- **Automático** (seletor ao lado do campo do link): páginas de vídeo do YouTube, Vimeo,
  Dailymotion, Twitch, TikTok, Instagram, Facebook, X (Twitter) e Pinterest viram vídeo na qualidade padrão;
  qualquer outro link é baixado como arquivo. Para os
  [outros sites do yt-dlp](https://github.com/yt-dlp/yt-dlp/blob/master/supportedsites.md),
  escolha uma das opções **Vídeo** ou **Só áudio (MP3)** antes de adicionar.
- **Nome do arquivo**: o título do vídeo. Nas redes sociais, onde o título é a legenda do post, vale
  `rede-autor-id`, como `instagram-nosense.toons-ABC123.mp4`; se a rede não informar o autor, `rede-id`.
  Do autor ficam só letras latinas, números, `.`, `_` e `-`; emojis e outros alfabetos saem.
- **Redes sociais**: só posts públicos. Do Instagram (posts), do Facebook, do X, do TikTok e do Pinterest vêm também as
  **fotos**, no maior tamanho que a rede informa. Um post com um só item vira um arquivo; com vários, uma
  pasta `rede-autor-id` com `rede-autor-id-1.jpg`, `rede-autor-id-2.mp4`..., que é um item só na lista.
  Excluir com os arquivos apaga só o que o Rusc pôs nessa pasta. Se faltar algum item, o download falha em
  vez de entregar o post incompleto. **Só áudio (MP3)** ignora as fotos. Nas regras
  automáticas, um post conta como **Vídeos**, mesmo que só tenha fotos. No TikTok, o yt-dlp
  dá preferência à versão sem marca d'água, quando a rede a oferece. O Rusc não apaga marcas gravadas na
  imagem. As fotos não precisam de outro programa: o yt-dlp consulta a rede e o Rusc baixa as imagens
  (no Facebook, o próprio Rusc lê a página do post).
  Threads e Kwai não são suportados pelo yt-dlp. Respeite os direitos de quem publicou e as regras
  de cada rede.
- **Fotos do Facebook**: sem login, o Facebook às vezes nega o tamanho original, e a foto vem reduzida (cerca de
  600 pixels). Outras vezes só entrega a prévia do link: aí vem uma foto só, mesmo que o post tenha mais. Se ele
  exigir login para o post, o download falha com um aviso.
- **Qualidade padrão dos vídeos** (nas configurações): melhor, até 1080p (de fábrica), 720p, 480p ou só áudio.
  Nos limites de resolução o Rusc prefere H.264 + AAC em MP4, que tocam em qualquer programa do
  Windows; em "melhor" vale a escolha do yt-dlp.
- **Componentes**: são necessários o [yt-dlp](https://github.com/yt-dlp/yt-dlp), o
  [ffmpeg](https://github.com/yt-dlp/FFmpeg-Builds) (junta imagem e som, converte para MP3) e o
  [Deno](https://github.com/denoland/deno) (o yt-dlp precisa dele para o YouTube). O Rusc usa os
  que estiverem na `PATH`. Se faltar algum, o vídeo espera na fila e a janela oferece
  **Baixar componentes**: cerca de 155 MB de download (326 MB em disco) se faltarem os três, das
  páginas oficiais no GitHub, com o SHA-256 publicado conferido antes de instalar. Eles ficam em
  `%LOCALAPPDATA%\Rusc Downloader\tools`, sem mexer no resto do sistema.
- **Atualizações**: o Rusc procura versões novas do yt-dlp e do Deno 10 segundos depois de abrir e,
  com ele aberto, a cada 24 horas (sem internet, tenta de novo em 1 hora). É só uma consulta ao
  GitHub, sem baixar o pacote, e só acontece se o yt-dlp estiver instalado. Havendo versão nova, a
  janela mostra uma faixa com **Atualizar**; nada é baixado sem o clique. **Procurar atualizações**
  (nas configurações) verifica na hora: baixa e instala se houver versão nova, ou avisa **versão mais recente**.
  É a primeira coisa a tentar quando um site para de funcionar. Os vídeos em andamento precisam
  estar pausados para instalar.
  - A versão baixada vai para a pasta do Rusc e passa a valer no lugar da que estiver na `PATH`.
    Um Deno instalado por você na `PATH` não é verificado.
  - O ffmpeg não é verificado: o pacote é refeito quase todo dia, sem número de versão, e um
    antigo continua funcionando.
- **RAM**: o yt-dlp e o ffmpeg são processos separados que só existem enquanto baixam. Num
  *Job Object*, eles terminam junto com a pausa, a remoção ou o próprio núcleo.
- Os arquivos parciais ficam em `.rusc-video-<id>`, dentro da pasta de destino, e a pasta some no fim.
- **Limitações**: fora dos posts de redes sociais, um link baixa um vídeo só (listas ainda não); sem transmissões ao vivo; sem vídeos
  que exigem login. O limite de velocidade vale por vídeo, à parte dos outros downloads, e uma
  mudança nele só chega ao vídeo quando ele é retomado.

### Segurança dos arquivos baixados

**Mark-of-the-Web.** Todo arquivo concluído, inclusive vídeos, é registrado como vindo da internet
(`Zone.Identifier`, zona 3, com o link de origem e a página de referência quando houver; usuário e
senha do link são removidos). É o que faz o SmartScreen avisar antes de abrir um programa
desconhecido e o Office usar o Modo Protegido.

- O Rusc usa a API oficial do Windows, `IAttachmentExecute`, a mesma dos navegadores: ela respeita
  as políticas e as zonas configuradas no PC e entrega o arquivo ao antivírus registrado no Windows,
  seja o Defender ou outro. Se ela não estiver disponível, o Rusc grava a marca diretamente.
- Se o antivírus ou uma política do Windows apagar o arquivo nessa hora, o download aparece como
  **Falhou**, com o motivo.
- Pendrives em FAT32/exFAT não guardam a marca; o download conclui normalmente.
- Em arquivos grandes, o download pode levar alguns segundos a mais para passar a **Concluído**,
  enquanto o antivírus lê o arquivo.

**Verificação com o Microsoft Defender** (opcional, desligada por padrão). Ligue **Verificar downloads
com o Microsoft Defender** nas configurações para verificar cada download ao concluir, ou clique com o botão
direito num download concluído e escolha **Verificar com o Defender**. O resultado aparece na linha:

| Na lista | Significado |
|---|---|
| verificando com o Defender... | Na vez dele ou em andamento |
| nenhuma ameaça encontrada (Defender) | O Defender não achou nada |
| AMEAÇA ENCONTRADA: *nome* | Em vermelho e sem o botão **Abrir** |
| removido pelo antivírus durante a verificação | A proteção em tempo real tirou o arquivo do lugar |
| não verificado: *motivo* | Ex.: Defender desativado. Os detalhes vão para o `rusc-core.log` |

- O Rusc chama o `MpCmdRun.exe` do próprio Windows, um arquivo por vez, e ele só existe enquanto
  verifica. Fechar o Rusc no meio não perde o pedido: a verificação recomeça na próxima abertura.
- O Rusc **só informa**: não apaga nem põe nada em quarentena (`-DisableRemediation`). Nesse modo o
  Defender também ignora as exclusões configuradas nele.
- **Com outro antivírus** (Kaspersky, Avast etc.), o Windows desliga o Defender. O Rusc pergunta à
  Central de Segurança do Windows quem está ativo e, se não for o Defender, mostra o nome do
  antivírus nas configurações no lugar da opção e não tenta verificar. Os arquivos continuam recebendo o
  Mark-of-the-Web e passando pela proteção do seu antivírus. Se o Defender voltar, a opção reaparece
  quando a janela for reaberta, como você a deixou.
- Verificações que falharam somem da lista na próxima abertura do Rusc.
- Com a proteção em tempo real ligada, o Windows já examina os arquivos sozinho; esta opção serve
  para ver o resultado na lista e para quem a mantém desligada.

### Área de transferência

Ao copiar um link `http://` ou `https://` de arquivo (ou da página de um vídeo, nos sites do modo
Automático, com um seletor de qualidade), a janela aparece (ou, se já estiver aberta,
só mostra a oferta) com uma faixa **Link copiado: nome.ext** e os botões **Adicionar** e
**Ignorar**. Nada é baixado sem você clicar em Adicionar; o link vai para a fila selecionada.
A janela não rouba o foco do programa em que você está: o Windows só pisca o botão dela na
barra de tarefas.

- Liga/desliga em **Capturar links copiados**, nas configurações (ligado por padrão; fica salvo
  no banco).
- Só é oferecido quando o texto copiado é **um único link**, de vídeo ou cujo nome termina numa extensão de
  download: compactados (`zip`, `rar`, `7z`, `tar`, `gz`...), programas (`exe`, `msi`, `msix`,
  `apk`, `dmg`, `deb`...), imagens de disco (`iso`, `img`, `vhd`...), vídeo (`mp4`, `mkv`,
  `webm`...), áudio (`mp3`, `flac`, `m4a`...) e documentos (`pdf`, `epub`, `docx`, `xlsx`...).
  Páginas e imagens ficam de fora. Posts do Instagram, do Facebook, do X e do Pinterest são sempre oferecidos, porque
  pelo link não dá para saber o que têm. Lista completa em
  [`crates/rusc-core/src/clipboard.rs`](crates/rusc-core/src/clipboard.rs).
- O mesmo link não é oferecido de novo (o núcleo lembra os últimos 64 oferecidos) nem quando
  já está na lista de downloads.
- Conteúdo marcado por gerenciadores de senha (`ExcludeClipboardContentFromMonitorProcessing`)
  é ignorado sem ser lido.
- Sem polling: o núcleo registra uma janela invisível só de mensagens com
  `AddClipboardFormatListener` e fica parado até o Windows avisar de uma cópia. O texto só é
  lido com a opção ligada, e textos longos (mais de 4096 caracteres) são descartados sem copiar.

### Janela

A janela tem três partes: o campo do link em cima, a lista no meio e as filas no rodapé. O resto
fica nas configurações.

Os downloads mais novos ficam no topo e os mais antigos embaixo.

Cada download ocupa uma linha compacta, com progresso, velocidade, tempo restante e, à direita, a
data e a hora em que foi adicionado (a barra some quando ele termina). As ações são botões com ícone, sempre encostados à direita; pare o mouse sobre
um deles para ver o nome:

- Em andamento: **Pausar/Retomar**, **Atualizar link** (para links expirados, quando pausado ou com
  falha: cole o link novo no campo de cima antes de clicar) e **Remover da lista**.
- Concluídos: **Abrir** (no programa padrão), **Abrir pasta** (Explorer com o arquivo selecionado)
  e **Remover da lista**.
- Concluídos cujo arquivo foi **apagado, movido ou renomeado** fora do Rusc: o nome aparece riscado,
  com "Apagado ou movido da pasta", e só resta **Remover da lista**. A janela confere as pastas a cada
  2 segundos enquanto está aberta (e não minimizada). Se o arquivo voltar, a linha volta ao normal.
  Pendrive desconectado ou pasta de rede fora do ar não contam como apagado.

Nome comprido é cortado com reticências; passe o mouse para ver o nome inteiro. Avisos e erros
aparecem no rodapé, no lugar do resumo da fila, e somem quando a próxima ação dá certo ou após
alguns segundos. Fechar a janela não interrompe os downloads.

**Buscar na lista** (lupa à direita de **Adicionar**, ou **Ctrl+F**). A lista vai filtrando enquanto
você digita:

- Procura no nome do arquivo e no site de onde ele veio. Maiúsculas e acentos não importam, a ordem
  das palavras também não, e todas precisam combinar: `relatorio empresa` acha `Relatório.pdf`
  baixado de `empresa.com.br`. Também dá para colar o link inteiro.
- Datas digitadas valem pelo dia em que o download foi adicionado: `21/10`, `21/10/2026` ou
  `10/2026`.
- O seletor ao lado mostra só um mês (aparecem os meses que têm downloads). Serve para quando você
  lembra mais ou menos quando baixou, mas não o nome.
- A busca vale para a fila escolhida no rodapé; em **Todas as filas**, procura em tudo.
- **Esc** ou a lupa fecham a busca. Adicionar um download também fecha, para ele aparecer na lista.

A busca só encontra o que ainda está na lista: o que foi removido dela não aparece.

**Configurações** (botão à direita da lupa; clique de novo para voltar à lista). Cada
mudança vale na hora, sem botão de aplicar:

- **Velocidade máxima (KiB/s)** e **Downloads ao mesmo tempo** (somando todas as filas), ambos com
  `0` = sem limite.
- **Regras automáticas**: abre a lista de regras (veja [Regras automáticas](#regras-automáticas)).
- **Qualidade padrão dos vídeos** e **Procurar atualizações** dos componentes de vídeo.
- **Procurar atualizações** e **Avisar quando houver versão nova do Rusc** (veja
  [Atualizações do Rusc](#atualizações-do-rusc)).
- **Capturar links copiados** (veja [Área de transferência](#área-de-transferência)).
- **Verificar downloads com o Microsoft Defender** (veja
  [Segurança dos arquivos baixados](#segurança-dos-arquivos-baixados)).

Filas na janela:

- O seletor no rodapé mostra **Todas as filas** ou só uma fila. Links adicionados vão para a
  fila selecionada (em "Todas", para a Principal). Ao lado aparece o resumo da fila
  (limite, horário e se está aguardando o horário).
- **Nova fila** (`+`) e **Editar fila** (lápis, com uma fila selecionada) abrem um painel com nome, quantos downloads ao mesmo tempo,
  "Só baixar no horário" (início e fim digitados em qualquer minuto: `01:30`, `1:30`, `1h30`
  ou `0130`), os dias da semana e o que fazer com o PC
  [ao terminar a fila](#ação-ao-terminar-uma-fila). O ícone **ⓘ** ao lado dos horários explica, ao parar
  o mouse, os que passam da meia-noite.
  No mesmo painel fica **Excluir fila** (os downloads dela vão para a Principal).
- **Iniciar agora** aparece quando a fila selecionada está aguardando o horário.
- O ícone **ⓘ** ao lado dos botões do rodapé lembra o que há no menu do botão direito.
- Clique com o **botão direito** num download que está esperando para mudar a vez dele: **Baixar
  primeiro**, **Baixar antes**, **Baixar depois** ou **Baixar por último**. O lugar na lista não muda,
  só o número da vez. No mesmo menu ficam **Verificar com o Defender** (nos concluídos) e
  **Mover para a fila** ▸ (outra fila).

## Extensão do navegador (Chrome, Edge e Brave)

No Firefox a instalação e alguns detalhes são diferentes: veja
[Extensão no Firefox](#extensão-no-firefox).

Testada no Chrome, no Edge e no Brave (Windows). O Brave usa o mesmo registro feito
pelo `rusc-host.exe --install`; não precisa de passo extra.

A extensão captura os downloads do navegador e os entrega ao Rusc, **sem hooks nem injeção
de DLL**: usa só as APIs oficiais (`chrome.downloads` e native messaging).

Como funciona:

1. Quando um download começa, o navegador pergunta o nome do arquivo
   (`downloads.onDeterminingFilename`). Nessa hora já se sabe a URL final, o nome, o tamanho
   e o tipo, e nada foi gravado ainda.
2. Se as regras mandam capturar, a extensão envia URL, nome, página de origem (`Referer`),
   cookies do site e o `User-Agent` do navegador ao `rusc-host.exe`, que repassa ao núcleo
   pelo named pipe (iniciando o `rusc-core.exe` se ele estiver fechado).
3. Se o Rusc aceitou, o download do navegador é cancelado e some da lista; o ícone da extensão
   mostra ✓. Se o Rusc não respondeu em 12 s (ou recusou), **o navegador continua o download
   normalmente** e o ícone mostra `!`.

Recursos:

- **Menu de contexto** "Baixar com Rusc" em links e "Baixar mídia com Rusc" em vídeo, áudio
  e imagem (se o Rusc falhar, baixa pelo navegador). Links de páginas de vídeo (YouTube, Vimeo etc.) e de posts de redes sociais não
  são enviados pela extensão, por causa das regras das lojas: o ícone mostra `!`. Para baixá-los, veja
  [Vídeos (yt-dlp)](#vídeos-yt-dlp).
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

### Instalar a extensão

O instalador do Rusc já registra o `rusc-host.exe` nos navegadores. Falta a extensão, uma vez só:

- **Chrome e Brave**: abra a página do Rusc na [Chrome Web Store](https://chromewebstore.google.com/detail/rusc-downloader/nolnkpgjmjgjnlchkjglelpeffgcedak)
  e clique em **Usar no Chrome** (no Brave, o botão equivalente).
- **Edge**: abra a página do Rusc nos [Complementos do Edge](https://microsoftedge.microsoft.com/addons/detail/lpmcfpcfpfgjfpclnpebcanplohmamfk)
  e clique em **Obter**.
- **Firefox**: abra a página do Rusc no [Firefox Add-ons](https://addons.mozilla.org/addon/rusc-downloader/) e clique
  em **Adicionar ao Firefox**.

Depois clique no ícone da extensão: deve aparecer **Conectado ao Rusc**. Se aparecer **Rusc indisponível**,
atualize o Rusc: a extensão das lojas precisa da 0.3.0 ou mais nova (no Edge, da 0.3.1).

Se você já usava a extensão carregada pela pasta, remova-a antes: as duas juntas capturariam o mesmo download.

### Carregar pela pasta

Só é preciso para testar mudanças no código ou para não usar as lojas. A extensão vai junto, na pasta
`extension` do programa (no Firefox, veja [Testar no Firefox](#testar-no-firefox)):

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

3. Carregue a pasta `extension` do repositório, como em [Carregar pela pasta](#carregar-pela-pasta).

4. Teste:
   - Clique no ícone da extensão: deve aparecer **Conectado ao Rusc 0.5.0** (se o núcleo estava
     fechado, ele é iniciado e aparece na bandeja).
   - Baixe um arquivo grande (> 1 MB): ele deve sumir do navegador e aparecer na janela do Rusc.
   - Clique com o botão direito num link → **Baixar com Rusc**.
   - Segure **Alt** e clique num link de download: ele fica com o navegador.
   - Fallback: rode `rusc-host.exe --uninstall`, recarregue a extensão e baixe algo: o
     download continua no navegador e o ícone mostra `!`. Depois rode `--install` de novo.

Depuração: em `chrome://extensions` (ou `edge://extensions`), clique em **service worker** na
extensão para ver o console. Testes das regras: `node --test extension/test/rules.test.mjs`.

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
4. Preencha o formulário com os textos de [`assets/loja/chrome.md`](assets/loja/chrome.md) e envie para revisão.

Para atualizar a extensão já publicada: na aba **Pacote** do item, envie o zip novo, com um número de versão
maior, e mande para revisão. A versão anterior continua na loja até a nova ser aprovada.

### Publicar na loja do Edge

O zip é o mesmo do Chrome: envie-o no [Partner Center](https://partner.microsoft.com/dashboard/microsoftedge/).
O formulário aceita os mesmos textos de [`assets/loja/chrome.md`](assets/loja/chrome.md). O ID lá é outro
(**CRX ID** `lpmcfpcfpfgjfpclnpebcanplohmamfk`), autorizado no `rusc-host` a partir da 0.3.1: publique antes essa
versão do Rusc, ou uma mais nova.

Para atualizar a extensão já publicada, envie o zip novo, com um número de versão maior, e clique em **Publish**.
Para trocar o pacote durante a análise, use antes **Cancel submission** na visão geral da extensão: a análise
recomeça.

A loja só oferece a página nos idiomas que o pacote declara, nas pastas de `extension/_locales` (português e
inglês). Hoje elas traduzem só a descrição curta; a interface da extensão é em português.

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

### Testar no Firefox

Para usar no dia a dia, [instale pela loja](#instalar-a-extensão). O Firefox comum só instala de vez extensões
assinadas pela Mozilla; para testar mudanças no código, a pasta pode ser carregada até o Firefox ser fechado:

1. Registre o host. O instalador faz isso a partir da 0.3.0; pelo código, compile e
   rode `.\target\release\rusc-host.exe --install`.
2. Abra `about:debugging#/runtime/this-firefox` e clique em **Carregar extensão temporária...**.
3. Escolha o arquivo `manifest.json` da pasta `extension`.
4. Clique no ícone da extensão (no botão de peça de quebra-cabeça): deve aparecer **Conectado ao Rusc**.

O console fica no botão **Inspecionar**, na mesma página.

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

## Contribuir

Problemas e sugestões vão em [issues](https://github.com/Bacurovisk/rusc-downloader/issues/new/choose).
Para enviar código, leia antes o [guia de contribuição](CONTRIBUTING.md) e o
[Código de Conduta](CODE_OF_CONDUCT.md). O que já existe e o que falta em acessibilidade está em
[ACCESSIBILITY.md](ACCESSIBILITY.md).

Falhas de segurança **não** devem ser abertas como issue: siga a [política de segurança](SECURITY.md).

## Privacidade

Nada vai para os autores nem para terceiros. O que a extensão entrega ao Rusc e o que fica guardado no PC está na
[política de privacidade](PRIVACY.md).

## Licença

[GPL-3.0-or-later](LICENSE). O Rusc Downloader é e sempre será gratuito.
