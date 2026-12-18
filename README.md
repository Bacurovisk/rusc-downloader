# Rusc Downloader

Gerenciador de downloads **open source e 100% gratuito** para Windows, escrito em Rust.
Leve no uso de memória, com interface simples e direta.

> Status: **v0.1 em desenvolvimento (MVP)**. Ainda não há instalador.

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
| Fila simples (N downloads simultâneos) | ✅ |
| Limite global de velocidade | ✅ |
| "Atualizar link" para retomar links expirados | ✅ |
| Mark-of-the-Web nos arquivos baixados | ✅ |
| Janela básica (Slint), com "Abrir" e "Abrir pasta" nos downloads concluídos | ✅ |
| Ícone na bandeja (abrir janela, pausar/retomar tudo, sair; iniciar com o Windows opcional) | ✅ |

### Planejado (v0.2+)

- Extensão para Chrome/Edge (MV3 + native messaging), depois Firefox, sem hooks nem injeção de DLL
- Vídeos via `yt-dlp` (binário externo)
- Agendador e monitor da área de transferência
- Scan opcional com o Microsoft Defender
- Plugins isolados (Lua/WASM)
- Instalação via winget, Scoop e GitHub Releases, com builds reproduzíveis

Fora de escopo: limitações do próprio servidor ou da sua banda (não dá para resolver por software).

## Arquitetura

```
┌────────────┐   named pipe + JSON    ┌──────────────────────────────┐
│  rusc-ui   │ ─────────────────────▶ │          rusc-core           │
│  (Slint)   │ ◀───────────────────── │  fila · motor HTTP · SQLite  │
└────────────┘     eventos/respostas  └──────────────────────────────┘
┌────────────┐   native messaging            ▲
│  extensão  │ ──(mesmo protocolo, v0.2)─────┘
└────────────┘
```

O repositório é um workspace Cargo com três crates:

| Crate | Papel |
|---|---|
| `crates/rusc-ipc` | Protocolo: tipos das mensagens, enquadramento e transporte (named pipe). |
| `crates/rusc-core` | Núcleo (`rusc-core.exe`): motor de download, fila, limite de velocidade e estado em SQLite. |
| `crates/rusc-ui` | Janela (`rusc-ui.exe`): apenas cliente do núcleo; pode ser fechada sem parar os downloads. |

### Como um download funciona

1. O pedido é gravado no SQLite com status `queued`.
2. O servidor é sondado com `GET` + `Range: bytes=0-0` (tamanho, suporte a retomada, nome do arquivo).
3. Se o servidor aceita `Range`, o arquivo `nome.ext.rusc-part` é criado **já no tamanho final**
   e dividido em segmentos; cada conexão grava direto na sua posição do arquivo.
4. A cada ~3 s os dados são sincronizados no disco (`fsync`) e **só depois** o progresso é salvo
   no banco. Se o PC desligar, no máximo alguns segundos são baixados de novo.
5. Nas retomadas, o `If-Range` com o ETag garante que versões diferentes do arquivo não se misturem.
6. No fim, o `.rusc-part` é apenas renomeado (instantâneo) e recebe o Mark-of-the-Web
   (`Zone.Identifier`), para o Windows/SmartScreen saber que ele veio da internet.

O HTTP/2 está desativado de propósito: nele todas as "conexões" seriam multiplexadas numa
só conexão TCP, anulando o ganho do multi-conexão.

### Protocolo IPC

Cada mensagem é um JSON UTF-8 precedido de um `u32` little-endian com o tamanho
(o mesmo formato do native messaging dos navegadores, limite de 1 MiB).
No Windows o canal é `\\.\pipe\rusc-downloader` (só clientes locais).

```jsonc
// cliente → núcleo
{"id": 1, "method": "add", "params": {"url": "https://exemplo.com/arquivo.zip"}}
{"id": 2, "method": "pause", "params": {"id": 7}}
{"id": 3, "method": "list"}

// núcleo → cliente
{"kind": "response", "id": 2, "data": {"download": { ... }}}
{"kind": "response", "id": 9, "error": "download 99 não encontrado"}
{"kind": "event", "event": {"type": "download_updated", "download": { ... }}}
```

Métodos: `hello`, `add`, `list`, `pause`, `resume`, `remove`, `refresh_url`,
`get_settings`, `set_settings`, `show_window`, `shutdown`. Os tipos completos estão em
[`crates/rusc-ipc/src/protocol.rs`](crates/rusc-ipc/src/protocol.rs).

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

### Bandeja do sistema

O núcleo mostra um ícone na área de notificação. Clique duplo abre a janela (ou traz para a
frente a que já está aberta); o botão direito tem **Abrir janela**, **Pausar tudo**,
**Retomar tudo**, **Iniciar com o Windows** (desligado por padrão; grava em
`HKCU\...\CurrentVersion\Run`) e **Sair**, que encerra o núcleo e fecha a janela.

Só existe um núcleo por usuário: abrir `rusc-core.exe` de novo apenas mostra a janela.
No build de release o núcleo não abre console; o log vai para
`%LOCALAPPDATA%\Rusc Downloader\rusc-core.log`.

### Janela

Cada download mostra progresso, velocidade e tempo restante, com **Pausar/Retomar**,
**Atualizar link** (para links expirados) e **Remover**. Nos concluídos aparecem
**Abrir** (abre o arquivo no programa padrão) e **Abrir pasta** (abre o Explorer com o
arquivo selecionado). Erros aparecem no rodapé e somem quando a próxima ação dá certo
ou após alguns segundos. Fechar a janela não interrompe os downloads.

## Licença

[GPL-3.0-or-later](LICENSE). O Rusc Downloader é e sempre será gratuito.
