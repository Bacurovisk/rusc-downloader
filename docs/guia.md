# Guia do Rusc Downloader

Tudo o que o Rusc faz, em detalhes. Para instalar e conhecer o programa, comece pelo [README](../README.md).

| Baixar | Organizar | Cuidar do programa |
|---|---|---|
| [Janela](#janela) | [Filas e agendador](#filas-e-agendador) | [Segurança dos arquivos baixados](#segurança-dos-arquivos-baixados) |
| [Vídeos e redes sociais](#vídeos-yt-dlp) | [Ação ao terminar uma fila](#ação-ao-terminar-uma-fila) | [Bandeja do sistema](#bandeja-do-sistema) |
| [Área de transferência](#área-de-transferência) | [Regras automáticas](#regras-automáticas) | [Atualizações do Rusc](#atualizações-do-rusc) |
| [Extensão do navegador](extensao.md) | [Idiomas](#idiomas) | [Plugins](#plugins-experimental) |
| | | [Versão da Microsoft Store](#versão-da-microsoft-store) |

## Janela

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
  `10/2026`. A ordem é a do seu Windows: numa região que escreve o mês primeiro, use `10/21`.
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
- **Idioma**: **Automático** (o padrão, que usa o idioma do Windows), português ou inglês. Troca na hora, na
  janela, na bandeja e nas mensagens (veja [Idiomas](#idiomas)).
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

## Vídeos (yt-dlp)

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

## Área de transferência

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
  [`crates/rusc-core/src/clipboard.rs`](../crates/rusc-core/src/clipboard.rs).
- O mesmo link não é oferecido de novo (o núcleo lembra os últimos 64 oferecidos) nem quando
  já está na lista de downloads.
- Conteúdo marcado por gerenciadores de senha (`ExcludeClipboardContentFromMonitorProcessing`)
  é ignorado sem ser lido.
- Sem polling: o núcleo registra uma janela invisível só de mensagens com
  `AddClipboardFormatListener` e fica parado até o Windows avisar de uma cópia. O texto só é
  lido com a opção ligada, e textos longos (mais de 4096 caracteres) são descartados sem copiar.

## Filas e agendador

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

## Ação ao terminar uma fila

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

## Regras automáticas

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

## Segurança dos arquivos baixados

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
  quando as configurações forem reabertas, como você a deixou.
- Logo depois de ligar o PC, o Windows pode levar um tempo para informar o antivírus. Nesse intervalo a
  opção do Defender pode aparecer; com as configurações abertas, ela dá lugar ao nome do antivírus
  sozinha, em poucos segundos depois que o Windows o reconhecer.
- Verificações que falharam somem da lista na próxima abertura do Rusc.
- Com a proteção em tempo real ligada, o Windows já examina os arquivos sozinho; esta opção serve
  para ver o resultado na lista e para quem a mantém desligada.

## Idiomas

O Rusc vem em **português (Brasil)** e **inglês**. A opção **Automático**, que já vem escolhida, usa o idioma do
Windows; se ele não estiver disponível no Rusc, vale o inglês.
Datas seguem a região do Windows, não o idioma escolhido. A extensão segue o idioma do navegador.

**Criar ou corrigir um idioma**, sem compilar nada:

1. Em **Configurações**, clique no lápis ao lado de **Idioma**. O Rusc cria um arquivo de texto com tudo o que
   há para traduzir, em `%LOCALAPPDATA%\Rusc Downloader\languages`, e o abre.
2. Troque `@code` pelo código do idioma (ex.: `es`), `@name` pelo nome que aparece na lista e, em cada linha,
   só o que vem **depois** do sinal de igual. O que está entre chaves, como `{name}`, não muda; `\n` é uma
   quebra de linha.
3. Salve, abra as **Configurações** de novo e escolha o idioma. Depois de cada mudança no arquivo, basta
   reabrir as configurações.

```
@code = es
@name = Español
@decimal = ,

Abrir pasta = Abrir carpeta
```

O que faltar aparece em inglês. Para corrigir um idioma que já existe, use o código dele (`en` ou `pt-BR`) e
deixe só as linhas que mudam. Ficou bom? Mande o arquivo numa
[issue](https://github.com/Bacurovisk/rusc-downloader/issues) para ele vir junto com o Rusc.

Como a tradução funciona no código está em [Traduções](desenvolvimento.md#traduções).

## Bandeja do sistema

O núcleo mostra um ícone na área de notificação. Clique duplo abre a janela (ou traz para a
frente a que já está aberta); o botão direito tem **Abrir janela**, **Pausar tudo**,
**Retomar tudo**, **Iniciar com o Windows** (desligado por padrão; grava em
`HKCU\...\CurrentVersion\Run`) e **Sair**, que encerra o núcleo e fecha a janela.

Só existe um núcleo por usuário: abrir `rusc-core.exe` de novo apenas mostra a janela.
Opções: `rusc-core.exe --open` inicia já com a janela aberta (é o que o atalho do menu Iniciar usa) e
`rusc-core.exe --quit` encerra o núcleo que está rodando e espera ele terminar.
No build de release o núcleo não abre console; o log vai para
`%LOCALAPPDATA%\Rusc Downloader\rusc-core.log`.

## Atualizações do Rusc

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
recarregue-a depois de atualizar o Rusc (veja [Carregar pela pasta](extensao.md#carregar-pela-pasta)).

## Versão da Microsoft Store

Está na [Microsoft Store](https://apps.microsoft.com/detail/9N62127CBKCX). É o mesmo Rusc, num pacote (MSIX) para o Windows 11, com estas diferenças:

- **Atualizações** vêm pela loja. A janela não procura versões novas do Rusc; os componentes de vídeo continuam
  sendo atualizados por ela. O número da versão na loja tem 1 a mais no começo: a 0.6.0 aparece lá como 1.6.0.
- **Captura pelo navegador**: precisa ser conectada, uma vez em cada navegador. Clique no ícone da extensão, em
  **Conectar…**, deixe o navegador abrir o Rusc e responda **Sim**
  ([passo a passo](extensao.md#conectar-ao-rusc-da-microsoft-store)).
- **O Rusc precisa estar aberto** para capturar, nem que seja só na bandeja: a extensão não consegue abri-lo sozinha
  a cada download. Por isso ele oferece iniciar com o Windows. Com ele fechado, o navegador baixa normalmente.
- Para desligar a captura, desmarque **Captura pelo navegador** nas configurações.
- **Iniciar com o Windows** aparece em **Configurações do Windows → Aplicativos → Inicialização**. Se você desligar
  por lá, só dá para religar por lá.
- **Pasta de dados**: `%LOCALAPPDATA%\Packages\<nome do pacote>\LocalState`, no lugar de
  `%LOCALAPPDATA%\Rusc Downloader`. O Windows a apaga ao desinstalar; os arquivos baixados ficam.
- **Use uma só.** A versão da loja começa com a lista vazia e não abre junto com a do instalador. Quem trocar deve
  desinstalar a outra e, depois, abrir a que ficou.

## Plugins (experimental)

Um plugin é um pequeno programa em Lua que acrescenta algo ao Rusc. Dois vêm junto, desinstalados:

- **Versão mais nova do GitHub**: cole a página de um projeto (`https://github.com/dono/projeto`) e ele
  baixa o arquivo para Windows de 64 bits da última versão publicada.
- **Aviso no Telegram**: manda uma mensagem quando um download termina. Precisa de um bot seu; as
  instruções estão no começo do [`main.lua`](../plugins/telegram/main.lua) dele.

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

Ficam em `%LOCALAPPDATA%\Rusc Downloader\plugins`. Para criar o seu, veja o [guia](../plugins/README.md).
