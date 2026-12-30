//! Tipos das mensagens trocadas entre clientes e o núcleo.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Versão do protocolo. Incrementar quando houver mudança incompatível.
pub const PROTOCOL_VERSION: u32 = 1;

/// Identificador de um download (chave primária no SQLite).
pub type DownloadId = i64;

/// Identificador de uma fila.
pub type QueueId = i64;

/// A fila "Principal": sempre existe e não pode ser excluída.
pub const MAIN_QUEUE: QueueId = 1;

fn main_queue() -> QueueId {
    MAIN_QUEUE
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadStatus {
    Queued,
    Downloading,
    Paused,
    Completed,
    Failed,
}

impl DownloadStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Downloading => "downloading",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Failed => "failed",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "queued" => Self::Queued,
            "downloading" => Self::Downloading,
            "paused" => Self::Paused,
            "completed" => Self::Completed,
            "failed" => Self::Failed,
            _ => return None,
        })
    }

    /// O download ainda pode ser (re)iniciado pelo usuário.
    pub fn is_resumable_by_user(self) -> bool {
        matches!(self, Self::Paused | Self::Failed)
    }
}

/// Qualidade pedida para um vídeo baixado pelo yt-dlp.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VideoQuality {
    /// A melhor disponível.
    #[serde(rename = "best")]
    Best,
    /// Até 1080p (ou a mais próxima acima, se só houver maiores).
    #[default]
    #[serde(rename = "1080p")]
    P1080,
    #[serde(rename = "720p")]
    P720,
    #[serde(rename = "480p")]
    P480,
    /// Só o áudio, convertido para MP3.
    #[serde(rename = "audio")]
    Audio,
}

impl VideoQuality {
    pub const ALL: [Self; 5] = [Self::Best, Self::P1080, Self::P720, Self::P480, Self::Audio];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Best => "best",
            Self::P1080 => "1080p",
            Self::P720 => "720p",
            Self::P480 => "480p",
            Self::Audio => "audio",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|q| q.as_str() == s)
    }
}

/// Andamento da instalação de um componente.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolProgress {
    /// Nome para exibir (ex.: "ffmpeg").
    pub name: String,
    pub downloaded: u64,
    /// `0` quando o servidor não informou.
    pub total: u64,
}

/// Versão nova de um componente já instalado.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolUpdate {
    /// Nome para exibir (ex.: "yt-dlp").
    pub name: String,
    pub current: String,
    pub latest: String,
}

/// Resultado da última verificação de versões novas.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateCheck {
    /// Ainda não verificou.
    #[default]
    Never,
    Checking,
    /// Verificou; as novidades (se houver) estão em [`ToolsInfo::updates`].
    Done,
    /// Sem internet, GitHub fora do ar etc.
    Failed,
}

/// Situação dos componentes de vídeo (yt-dlp, ffmpeg e Deno).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ToolsInfo {
    /// Nomes dos que não foram encontrados. Vazio = dá para baixar vídeos.
    pub missing: Vec<String>,
    /// Tamanho aproximado do download dos que faltam, em bytes.
    pub download_size: u64,
    /// Versão do yt-dlp em uso, se já foi consultada.
    #[serde(default)]
    pub ytdlp_version: Option<String>,
    /// Instalação ou atualização em andamento.
    #[serde(default)]
    pub installing: Option<ToolProgress>,
    /// Versões novas à espera de o usuário mandar instalar.
    #[serde(default)]
    pub updates: Vec<ToolUpdate>,
    #[serde(default)]
    pub check: UpdateCheck,
    /// Por que a última instalação falhou.
    #[serde(default)]
    pub error: Option<String>,
}

/// Versão nova do próprio Rusc.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AppUpdate {
    /// Versão em uso.
    pub current: String,
    /// Versão mais nova publicada, se for mais nova que a em uso.
    #[serde(default)]
    pub latest: Option<String>,
    #[serde(default)]
    pub check: UpdateCheck,
    /// O Rusc pode se atualizar sozinho. `false` no zip e no Scoop: só avisa.
    #[serde(default)]
    pub can_install: bool,
    /// Download do instalador em andamento (completo = instalador aberto).
    #[serde(default)]
    pub installing: Option<ToolProgress>,
    /// Por que a última tentativa falhou.
    #[serde(default)]
    pub error: Option<String>,
}

/// Verificação de um arquivo concluído com o Microsoft Defender.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ScanState {
    /// Esperando a vez ou sendo verificado.
    Scanning,
    Clean,
    /// Ameaça encontrada; o arquivo continua no lugar.
    Threat {
        /// Nome dado pelo Defender, se ele informou.
        #[serde(default)]
        name: Option<String>,
    },
    /// O antivírus tirou o arquivo do lugar durante a verificação.
    Removed,
    /// Não deu para verificar.
    Failed {
        reason: String,
    },
}

/// Estado de um download como visto pelos clientes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DownloadInfo {
    pub id: DownloadId,
    pub url: String,
    /// Nome final do arquivo (vazio enquanto ainda não foi descoberto).
    pub file_name: String,
    /// Pasta de destino.
    pub dir: String,
    /// Tamanho total, se o servidor informou.
    pub total_size: Option<u64>,
    /// Bytes já gravados em disco.
    pub downloaded: u64,
    pub status: DownloadStatus,
    /// Velocidade atual em bytes/s (0 quando parado).
    pub speed: u64,
    /// Número de conexões configurado.
    pub connections: u32,
    /// O servidor aceita `Range` (dá para retomar e dividir em partes).
    pub resumable: bool,
    pub error: Option<String>,
    /// Segundos desde a época Unix.
    pub created_at: i64,
    /// Fila a que o download pertence.
    #[serde(default = "main_queue")]
    pub queue_id: QueueId,
    /// Ordem na lista (menor = antes). Dentro de uma fila, define quem começa primeiro.
    #[serde(default)]
    pub position: i64,
    /// Vídeo baixado pelo yt-dlp nesta qualidade (`None` = arquivo comum).
    #[serde(default)]
    pub video: Option<VideoQuality>,
    /// Verificação com o Defender (`None` = não foi pedida).
    #[serde(default)]
    pub scan: Option<ScanState>,
}

/// Pedido para adicionar um download.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AddDownload {
    pub url: String,
    /// Pasta de destino. `None` usa a pasta padrão das configurações, com a
    /// subpasta da regra automática que combinar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    /// Nome do arquivo. `None` descobre pelo servidor/URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
    /// Conexões simultâneas. `None` usa o padrão das configurações.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connections: Option<u32>,
    /// Página de origem (enviado como `Referer`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub referrer: Option<String>,
    /// Cabeçalho `Cookie` do navegador (para links que exigem login).
    /// Fica só no banco local e é apagado quando o download termina.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cookies: Option<String>,
    /// `User-Agent` do navegador (alguns servidores só respondem a ele).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
    /// Adiciona pausado, sem entrar na fila.
    #[serde(default)]
    pub start_paused: bool,
    /// Fila de destino. `None` usa a da regra automática que combinar ou a Principal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_id: Option<QueueId>,
    /// Baixar como vídeo, com o yt-dlp, nesta qualidade. `None` decide pelo
    /// link: páginas de sites de vídeo conhecidos usam a qualidade padrão das
    /// configurações; o resto é baixado como arquivo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<VideoQuality>,
}

/// Dias da semana em bits: bit 0 = segunda ... bit 6 = domingo.
pub mod days {
    pub const MONDAY: u8 = 1 << 0;
    pub const TUESDAY: u8 = 1 << 1;
    pub const WEDNESDAY: u8 = 1 << 2;
    pub const THURSDAY: u8 = 1 << 3;
    pub const FRIDAY: u8 = 1 << 4;
    pub const SATURDAY: u8 = 1 << 5;
    pub const SUNDAY: u8 = 1 << 6;
    pub const WEEKDAYS: u8 = 0b001_1111;
    pub const ALL: u8 = 0b111_1111;
}

/// Agendamento de uma fila: ela só inicia downloads dentro da janela de horário.
///
/// Horários em minutos desde a meia-noite (hora local). Se `stop` for menor que
/// `start`, a janela atravessa a meia-noite (ex.: 23:00–06:00; o dia marcado é o
/// do início). Se `stop == start`, a janela dura 24 horas a partir do início.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Schedule {
    pub enabled: bool,
    pub start: u16,
    pub stop: u16,
    /// Dias em que a janela começa (ver [`days`]).
    pub days: u8,
}

impl Default for Schedule {
    fn default() -> Self {
        Self {
            enabled: false,
            start: 2 * 60,
            stop: 6 * 60,
            days: days::ALL,
        }
    }
}

/// Minutos num dia.
pub const MINUTES_PER_DAY: u16 = 24 * 60;

impl Schedule {
    /// A fila pode rodar no dia `weekday` (0 = segunda) às `minute` (desde a meia-noite)?
    /// Sem agendamento, sempre pode.
    pub fn is_open(&self, weekday: u8, minute: u16) -> bool {
        if !self.enabled {
            return true;
        }
        let day = |d: u8| self.days & (1 << (d % 7)) != 0;
        let yesterday = (weekday + 6) % 7;
        let (start, stop) = (self.start, self.stop);
        if start < stop {
            day(weekday) && (start..stop).contains(&minute)
        } else {
            // Atravessa a meia-noite (ou 24 h quando start == stop).
            (day(weekday) && minute >= start) || (day(yesterday) && minute < stop)
        }
    }

    /// Minutos inteiros (1 a 1440) de `minute` até o próximo horário de início
    /// ou de fim, seja qual for o dia. `None` sem agendamento.
    pub fn minutes_to_next_boundary(&self, minute: u16) -> Option<u16> {
        if !self.enabled {
            return None;
        }
        let until = |t: u16| {
            let d = (t % MINUTES_PER_DAY + MINUTES_PER_DAY - minute % MINUTES_PER_DAY)
                % MINUTES_PER_DAY;
            if d == 0 { MINUTES_PER_DAY } else { d }
        };
        Some(until(self.start).min(until(self.stop)))
    }

    /// Valores dentro dos limites (horários < 24h, só 7 bits de dias).
    pub fn normalized(self) -> Self {
        Self {
            enabled: self.enabled,
            start: self.start.min(MINUTES_PER_DAY - 1),
            stop: self.stop.min(MINUTES_PER_DAY - 1),
            days: self.days & days::ALL,
        }
    }
}

/// O que fazer com o PC quando uma fila termina.
///
/// A ordem é a da prioridade: se duas filas terminam juntas, vale a maior.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum FinishAction {
    #[default]
    Nothing,
    Sleep,
    Hibernate,
    Shutdown,
}

impl FinishAction {
    pub const ALL: [Self; 4] = [Self::Nothing, Self::Sleep, Self::Hibernate, Self::Shutdown];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Nothing => "nothing",
            Self::Sleep => "sleep",
            Self::Hibernate => "hibernate",
            Self::Shutdown => "shutdown",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.as_str() == s)
    }
}

/// Uma fila terminou e a ação dela está em contagem regressiva.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FinishCountdown {
    pub queue_id: QueueId,
    /// Nome da fila, para exibir.
    pub queue: String,
    pub action: FinishAction,
    /// Segundos que faltam.
    pub seconds: u32,
}

/// Situação da ação ao terminar uma fila.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FinishInfo {
    /// Contagem em andamento. Dá para cancelar com [`Request::CancelFinish`].
    #[serde(default)]
    pub countdown: Option<FinishCountdown>,
    /// A última ação falhou: qual e por quê.
    #[serde(default)]
    pub error: Option<(FinishAction, String)>,
}

/// Configuração de uma fila (para criar ou alterar).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueueConfig {
    pub name: String,
    /// Downloads desta fila ativos ao mesmo tempo.
    pub max_concurrent: u32,
    #[serde(default)]
    pub schedule: Schedule,
    /// O que fazer com o PC quando os downloads desta fila acabarem.
    #[serde(default)]
    pub on_finish: FinishAction,
}

/// Estado de uma fila como visto pelos clientes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueueInfo {
    pub id: QueueId,
    pub name: String,
    pub max_concurrent: u32,
    pub schedule: Schedule,
    /// Pode iniciar downloads agora (sem agendamento, dentro do horário ou
    /// "Iniciar agora").
    pub open: bool,
    /// Aberta fora do horário por "Iniciar agora" (vale até o próximo início
    /// ou fim de horário).
    pub forced: bool,
    #[serde(default)]
    pub on_finish: FinishAction,
}

/// Tipo de arquivo numa regra automática. As extensões de cada um ficam no núcleo.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    #[default]
    Any,
    Archive,
    Program,
    DiskImage,
    Video,
    Audio,
    Document,
    Image,
    /// As extensões estão em [`Rule::extensions`].
    Other,
}

impl FileKind {
    pub const ALL: [Self; 9] = [
        Self::Any,
        Self::Archive,
        Self::Program,
        Self::DiskImage,
        Self::Video,
        Self::Audio,
        Self::Document,
        Self::Image,
        Self::Other,
    ];
}

/// Regra automática: downloads deste tipo e deste site vão para esta subpasta
/// e esta fila. Vale a primeira da lista que combinar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub kind: FileKind,
    /// Só para [`FileKind::Other`], sem o ponto (ex.: `srt`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extensions: Vec<String>,
    /// Domínio (os subdomínios contam). Vazio = qualquer site.
    #[serde(default)]
    pub site: String,
    /// Subpasta da pasta de downloads, com `/` entre os níveis. Vazia = não muda.
    #[serde(default)]
    pub folder: String,
    /// `None` = não muda a fila.
    #[serde(default)]
    pub queue_id: Option<QueueId>,
}

/// Opção de um plugin que o usuário preenche na janela.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginField {
    pub key: String,
    pub label: String,
    /// Senha ou chave: a janela esconde o texto.
    #[serde(default)]
    pub secret: bool,
    #[serde(default)]
    pub value: String,
}

/// Plugin instalado ou, na conferência antes de instalar, o do arquivo `.zip`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    /// Únicos sites que o plugin acessa e de que vê os links.
    #[serde(default)]
    pub sites: Vec<String>,
    /// Vê os links adicionados desses sites e pode trocá-los.
    #[serde(default)]
    pub on_add: bool,
    /// Sabe nome, tamanho e site de cada download concluído.
    #[serde(default)]
    pub on_finish: bool,
    #[serde(default)]
    pub fields: Vec<PluginField>,
    #[serde(default)]
    pub enabled: bool,
    /// Os arquivos não são os que o usuário aprovou: não roda até aprovar de novo.
    #[serde(default)]
    pub changed: bool,
    /// Identifica o conteúdo exato que o usuário está aprovando.
    #[serde(default)]
    pub hash: String,
    /// O que deu errado na última vez que rodou (ou ao ler os arquivos).
    #[serde(default)]
    pub error: Option<String>,
    /// Na conferência: a versão já instalada, se houver.
    #[serde(default)]
    pub installed: Option<String>,
}

/// Para onde mover um download dentro da própria fila.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MoveTo {
    Top,
    Up,
    Down,
    Bottom,
}

/// Configurações globais do núcleo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub download_dir: String,
    /// Downloads ativos ao mesmo tempo **na fila Principal** (cada fila tem o
    /// seu limite; este campo é um atalho para o da Principal).
    pub max_concurrent: u32,
    /// Conexões por download quando o pedido não especifica.
    pub default_connections: u32,
    /// Limite global de velocidade em bytes/s. `0` = sem limite.
    pub speed_limit: u64,
    /// Máximo de downloads ao mesmo tempo somando todas as filas (vale junto
    /// com o limite de cada fila). `0` = sem limite.
    #[serde(default)]
    pub max_total: u32,
    /// Oferecer para baixar links de arquivo copiados para a área de transferência.
    #[serde(default = "yes")]
    pub clipboard_monitor: bool,
    /// Qualidade dos vídeos quando o pedido não especifica.
    #[serde(default)]
    pub video_quality: VideoQuality,
    /// Verificar cada download concluído com o Microsoft Defender.
    #[serde(default)]
    pub defender_scan: bool,
    /// Procurar versões novas do próprio Rusc ao abrir e uma vez por dia.
    #[serde(default = "yes")]
    pub update_check: bool,
    /// Atender a extensão pela conexão local. Só vale na cópia da Microsoft
    /// Store; nas outras, a extensão usa o `rusc-host`.
    #[serde(default = "yes")]
    pub browser_capture: bool,
    /// Código do idioma dos textos ("en"). Vazio = o do Windows.
    #[serde(default)]
    pub language: String,
}

fn yes() -> bool {
    true
}

/// Alteração parcial das configurações: só os campos presentes mudam.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SettingsPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_concurrent: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_connections: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed_limit: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_total: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clipboard_monitor: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_quality: Option<VideoQuality>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub defender_scan: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_check: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_capture: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

/// Pedido de um cliente. Formato JSON:
/// `{"id": 1, "method": "pause", "params": {"id": 7}}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Request {
    /// Primeira mensagem de cada conexão.
    Hello {
        client: String,
        protocol: u32,
    },
    Add(AddDownload),
    List,
    Pause {
        id: DownloadId,
    },
    Resume {
        id: DownloadId,
    },
    /// Remove da lista; `delete_file` apaga também o arquivo (parcial ou final).
    Remove {
        id: DownloadId,
        #[serde(default)]
        delete_file: bool,
    },
    /// "Atualizar link": troca a URL de um download (ex.: link expirado)
    /// mantendo o progresso, desde que o arquivo seja o mesmo.
    RefreshUrl {
        id: DownloadId,
        url: String,
    },
    GetSettings,
    SetSettings(SettingsPatch),
    ListQueues,
    AddQueue(QueueConfig),
    UpdateQueue {
        id: QueueId,
        config: QueueConfig,
    },
    /// Exclui a fila; os downloads dela vão para a Principal.
    RemoveQueue {
        id: QueueId,
    },
    /// Abre uma fila agendada fora do horário (até o próximo início ou fim).
    StartQueueNow {
        id: QueueId,
    },
    /// Regras automáticas, na ordem em que são conferidas.
    ListRules,
    /// Troca a lista inteira de regras. Só vale para os downloads seguintes.
    SetRules {
        rules: Vec<Rule>,
    },
    /// Plugins instalados.
    ListPlugins,
    /// Lê um plugin em `.zip`, sem instalar, para o usuário conferir o que ele pode fazer.
    InspectPlugin {
        path: String,
    },
    /// Instala e liga o plugin, se o conteúdo ainda for o que o usuário conferiu.
    InstallPlugin {
        path: String,
        hash: String,
    },
    /// Liga ou desliga. Para ligar, `hash` é o do conteúdo que o usuário aprovou.
    EnablePlugin {
        id: String,
        enabled: bool,
        #[serde(default)]
        hash: String,
    },
    /// Grava as opções do plugin (chave e valor).
    SetPluginSettings {
        id: String,
        values: BTreeMap<String, String>,
    },
    /// Apaga o plugin e as opções dele.
    RemovePlugin {
        id: String,
    },
    /// Situação da ação ao terminar uma fila.
    GetFinish,
    /// Cancela a contagem regressiva (ou dispensa o erro da última ação).
    CancelFinish,
    /// Move o download para outra fila (entra no fim dela).
    MoveToQueue {
        id: DownloadId,
        queue_id: QueueId,
    },
    /// Reordena o download dentro da fila dele.
    Reorder {
        id: DownloadId,
        to: MoveTo,
    },
    /// Verifica agora um download concluído com o Microsoft Defender.
    Scan {
        id: DownloadId,
    },
    /// Dá para verificar com o Defender neste PC?
    GetAntivirus,
    /// Situação dos componentes de vídeo (yt-dlp, ffmpeg, Deno).
    GetTools,
    /// Baixa do GitHub oficial os componentes que faltam. Só a pedido do usuário.
    InstallTools,
    /// Verifica se há versão nova dos componentes e, só nesse caso, baixa.
    UpdateTools,
    /// Situação da versão do próprio Rusc.
    GetAppUpdate,
    /// Procura agora uma versão nova do Rusc, sem baixar nada.
    CheckAppUpdate,
    /// Baixa a versão nova do Rusc, confere a assinatura e abre o instalador.
    /// Só a pedido do usuário.
    InstallAppUpdate,
    /// Mostra a janela (abre `rusc-ui` se nenhuma estiver conectada).
    ShowWindow,
    /// Pergunta ao usuário se a extensão com esta chave pode mandar downloads
    /// (só na cópia da Microsoft Store). `browser` é o nome a mostrar.
    PairBrowser {
        key: String,
        browser: String,
    },
    /// Encerra o núcleo (salvando o progresso).
    Shutdown,
}

/// Envelope de pedido com o identificador de correlação.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RequestEnvelope {
    pub id: u64,
    #[serde(flatten)]
    pub request: Request,
}

/// Dados de uma resposta bem-sucedida.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResponseData {
    Hello {
        server_version: String,
        protocol: u32,
    },
    Download(DownloadInfo),
    Downloads(Vec<DownloadInfo>),
    Settings(Settings),
    Queue(QueueInfo),
    Queues(Vec<QueueInfo>),
    Rules(Vec<Rule>),
    Plugins(Vec<PluginInfo>),
    PluginPreview(PluginInfo),
    Tools(ToolsInfo),
    AppUpdate(AppUpdate),
    Finish(FinishInfo),
    Antivirus {
        /// Antivírus que está no lugar do Defender. `None` = o Defender pode ser usado.
        replacing_defender: Option<String>,
    },
    Ok,
}

/// Notificações enviadas pelo núcleo sem pedido prévio.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    DownloadAdded {
        download: DownloadInfo,
    },
    DownloadUpdated {
        download: DownloadInfo,
    },
    DownloadRemoved {
        id: DownloadId,
    },
    SettingsChanged {
        settings: Settings,
    },
    /// Fila criada ou alterada (inclusive quando abre/fecha pelo horário).
    QueueChanged {
        queue: QueueInfo,
    },
    QueueRemoved {
        id: QueueId,
    },
    /// As regras automáticas mudaram.
    RulesChanged {
        rules: Vec<Rule>,
    },
    /// Plugin instalado, alterado ou removido, ou com erro novo.
    PluginsChanged {
        plugins: Vec<PluginInfo>,
    },
    /// Uma fila com ação ao terminar acabou: contagem regressiva (um evento
    /// por segundo), cancelamento ou erro.
    FinishChanged {
        finish: FinishInfo,
    },
    /// Pede para a janela aparecer na frente (ex.: clique duplo no ícone da bandeja).
    ShowWindow,
    /// Um link de arquivo foi copiado: a janela aparece e oferece adicioná-lo
    /// (nada é baixado sem o usuário confirmar).
    ClipboardOffer {
        url: String,
        /// Nome provável do arquivo (tirado da URL), para exibir.
        file_name: String,
        /// É a página de um vídeo (será baixado pelo yt-dlp).
        #[serde(default)]
        video: bool,
    },
    /// Os componentes de vídeo mudaram (instalação, andamento ou erro).
    ToolsChanged {
        tools: ToolsInfo,
    },
    /// A situação da versão do Rusc mudou (versão nova, andamento ou erro).
    AppUpdateChanged {
        update: AppUpdate,
    },
    /// O núcleo está encerrando (ex.: "Sair" na bandeja); a janela deve fechar.
    ShuttingDown,
}

/// Mensagem do núcleo para o cliente.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ServerMessage {
    Response {
        id: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        data: Option<ResponseData>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    Event {
        event: Event,
    },
}

impl ServerMessage {
    pub fn ok(id: u64, data: ResponseData) -> Self {
        Self::Response {
            id,
            data: Some(data),
            error: None,
        }
    }

    pub fn err(id: u64, error: impl Into<String>) -> Self {
        Self::Response {
            id,
            data: None,
            error: Some(error.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_json_shape() {
        let env = RequestEnvelope {
            id: 3,
            request: Request::Pause { id: 7 },
        };
        let json = serde_json::to_string(&env).unwrap();
        assert_eq!(json, r#"{"id":3,"method":"pause","params":{"id":7}}"#);
        let back: RequestEnvelope = serde_json::from_str(&json).unwrap();
        assert_eq!(back, env);
    }

    #[test]
    fn unit_request_without_params() {
        let env: RequestEnvelope = serde_json::from_str(r#"{"id":1,"method":"list"}"#).unwrap();
        assert_eq!(env.request, Request::List);
    }

    #[test]
    fn add_with_defaults() {
        let env: RequestEnvelope = serde_json::from_str(
            r#"{"id":2,"method":"add","params":{"url":"https://example.com/a.zip"}}"#,
        )
        .unwrap();
        match env.request {
            Request::Add(a) => {
                assert_eq!(a.url, "https://example.com/a.zip");
                assert!(a.connections.is_none());
                assert!(!a.start_paused);
            }
            other => panic!("inesperado: {other:?}"),
        }
    }

    #[test]
    fn rules_with_defaults() {
        let env: RequestEnvelope = serde_json::from_str(
            r#"{"id":6,"method":"set_rules","params":{"rules":[{"kind":"disk_image","folder":"ISOs"}]}}"#,
        )
        .unwrap();
        let Request::SetRules { rules } = env.request else {
            panic!("esperava set_rules");
        };
        assert_eq!(
            rules,
            [Rule {
                enabled: true,
                kind: FileKind::DiskImage,
                extensions: Vec::new(),
                site: String::new(),
                folder: "ISOs".into(),
                queue_id: None,
            }]
        );
    }

    #[test]
    fn add_from_browser() {
        let env: RequestEnvelope = serde_json::from_str(
            r#"{"id":5,"method":"add","params":{"url":"https://ex.com/a.zip","referrer":"https://ex.com/","cookies":"s=1","user_agent":"Mozilla/5.0","file_name":"a.zip"}}"#,
        )
        .unwrap();
        let Request::Add(a) = env.request else {
            panic!("esperava add");
        };
        assert_eq!(a.cookies.as_deref(), Some("s=1"));
        assert_eq!(a.user_agent.as_deref(), Some("Mozilla/5.0"));
        assert_eq!(a.file_name.as_deref(), Some("a.zip"));
    }

    #[test]
    fn server_message_roundtrip() {
        let msgs = vec![
            ServerMessage::ok(1, ResponseData::Ok),
            ServerMessage::err(2, "falhou"),
            ServerMessage::Event {
                event: Event::DownloadRemoved { id: 9 },
            },
            ServerMessage::Event {
                event: Event::ShowWindow,
            },
            ServerMessage::Event {
                event: Event::ShuttingDown,
            },
            ServerMessage::Event {
                event: Event::ClipboardOffer {
                    url: "https://ex.com/a.zip".into(),
                    file_name: "a.zip".into(),
                    video: false,
                },
            },
            ServerMessage::ok(3, ResponseData::Tools(ToolsInfo::default())),
            ServerMessage::Event {
                event: Event::FinishChanged {
                    finish: FinishInfo {
                        countdown: Some(FinishCountdown {
                            queue_id: 2,
                            queue: "Noite".into(),
                            action: FinishAction::Sleep,
                            seconds: 60,
                        }),
                        error: Some((FinishAction::Shutdown, "erro".into())),
                    },
                },
            },
            ServerMessage::Event {
                event: Event::AppUpdateChanged {
                    update: AppUpdate::default(),
                },
            },
        ];
        for m in msgs {
            let json = serde_json::to_string(&m).unwrap();
            let back: ServerMessage = serde_json::from_str(&json).unwrap();
            assert_eq!(back, m, "{json}");
        }
    }

    #[test]
    fn old_download_info_defaults_to_main_queue() {
        let json = r#"{"id":1,"url":"u","file_name":"","dir":"d","total_size":null,"downloaded":0,
            "status":"queued","speed":0,"connections":4,"resumable":false,"error":null,"created_at":0}"#;
        let d: DownloadInfo = serde_json::from_str(json).unwrap();
        assert_eq!(d.queue_id, MAIN_QUEUE);
        assert_eq!(d.position, 0);
    }

    #[test]
    fn queue_requests_json() {
        let env: RequestEnvelope = serde_json::from_str(
            r#"{"id":1,"method":"add_queue","params":{"name":"Noite","max_concurrent":2,
                "schedule":{"enabled":true,"start":60,"stop":420,"days":31}}}"#,
        )
        .unwrap();
        let Request::AddQueue(c) = env.request else {
            panic!("esperava add_queue");
        };
        assert_eq!(c.schedule.days, days::WEEKDAYS);
        let env: RequestEnvelope =
            serde_json::from_str(r#"{"id":2,"method":"reorder","params":{"id":5,"to":"top"}}"#)
                .unwrap();
        assert_eq!(
            env.request,
            Request::Reorder {
                id: 5,
                to: MoveTo::Top
            }
        );
        // Agendamento é opcional ao criar.
        let c: QueueConfig = serde_json::from_str(r#"{"name":"x","max_concurrent":1}"#).unwrap();
        assert!(!c.schedule.enabled);
        assert_eq!(c.on_finish, FinishAction::Nothing);
        let c: QueueConfig =
            serde_json::from_str(r#"{"name":"x","max_concurrent":1,"on_finish":"shutdown"}"#)
                .unwrap();
        assert_eq!(c.on_finish, FinishAction::Shutdown);
        for a in FinishAction::ALL {
            assert_eq!(serde_json::to_value(a).unwrap(), a.as_str());
            assert_eq!(FinishAction::parse(a.as_str()), Some(a));
        }
    }

    #[test]
    fn schedule_windows() {
        let off = Schedule::default();
        assert!(off.is_open(0, 0));
        // Dias úteis, 01:00–07:00.
        let s = Schedule {
            enabled: true,
            start: 60,
            stop: 420,
            days: days::WEEKDAYS,
        };
        assert!(!s.is_open(0, 59));
        assert!(s.is_open(0, 60));
        assert!(s.is_open(4, 419));
        assert!(!s.is_open(4, 420));
        assert!(!s.is_open(5, 120), "sábado fora");
        // Sexta 23:00 → sábado 06:00.
        let n = Schedule {
            enabled: true,
            start: 23 * 60,
            stop: 6 * 60,
            days: days::FRIDAY,
        };
        assert!(n.is_open(4, 23 * 60 + 30));
        assert!(n.is_open(5, 5 * 60));
        assert!(!n.is_open(5, 6 * 60));
        assert!(!n.is_open(5, 23 * 60 + 30), "sábado não está marcado");
        assert!(!n.is_open(3, 23 * 60 + 30));
        // start == stop: 24 h a partir do início.
        let d = Schedule {
            enabled: true,
            start: 8 * 60,
            stop: 8 * 60,
            days: days::SUNDAY,
        };
        assert!(d.is_open(6, 8 * 60));
        assert!(d.is_open(0, 7 * 60 + 59));
        assert!(!d.is_open(0, 8 * 60));
        assert!(!d.is_open(6, 7 * 60));
        // Próximo início/fim: 01:00 e 07:00.
        assert_eq!(s.minutes_to_next_boundary(0), Some(60));
        assert_eq!(
            s.minutes_to_next_boundary(60),
            Some(360),
            "já começou: falta o fim"
        );
        assert_eq!(
            s.minutes_to_next_boundary(7 * 60),
            Some(18 * 60),
            "amanhã 01:00"
        );
        assert_eq!(d.minutes_to_next_boundary(8 * 60), Some(MINUTES_PER_DAY));
        assert_eq!(off.minutes_to_next_boundary(0), None);
        // Nenhum dia marcado: nunca abre.
        let none = Schedule { days: 0, ..s };
        assert!(!none.is_open(0, 120));
    }

    #[test]
    fn old_settings_turn_new_options_on() {
        let s: Settings = serde_json::from_str(
            r#"{"download_dir":"d","max_concurrent":3,"default_connections":8,"speed_limit":0}"#,
        )
        .unwrap();
        assert!(s.clipboard_monitor);
        assert!(s.update_check);
        let p: SettingsPatch = serde_json::from_str(r#"{"clipboard_monitor":false}"#).unwrap();
        assert_eq!(p.clipboard_monitor, Some(false));
    }

    #[test]
    fn video_quality_json() {
        for q in VideoQuality::ALL {
            let json = serde_json::to_string(&q).unwrap();
            assert_eq!(json, format!("\"{}\"", q.as_str()));
            assert_eq!(VideoQuality::parse(q.as_str()), Some(q));
        }
        let a: AddDownload =
            serde_json::from_str(r#"{"url":"https://ex.com/v","video":"720p"}"#).unwrap();
        assert_eq!(a.video, Some(VideoQuality::P720));
        // Configurações antigas, sem o campo.
        let s: Settings = serde_json::from_str(
            r#"{"download_dir":"d","max_concurrent":3,"default_connections":8,"speed_limit":0}"#,
        )
        .unwrap();
        assert_eq!(s.video_quality, VideoQuality::P1080);
    }

    #[test]
    fn scan_json() {
        for (state, json) in [
            (ScanState::Clean, r#"{"state":"clean"}"#),
            (
                ScanState::Threat {
                    name: Some("Virus:Win32/X".into()),
                },
                r#"{"state":"threat","name":"Virus:Win32/X"}"#,
            ),
        ] {
            assert_eq!(serde_json::to_string(&state).unwrap(), json);
            assert_eq!(serde_json::from_str::<ScanState>(json).unwrap(), state);
        }
        // Configurações antigas: desligado.
        let s: Settings = serde_json::from_str(
            r#"{"download_dir":"d","max_concurrent":3,"default_connections":8,"speed_limit":0}"#,
        )
        .unwrap();
        assert!(!s.defender_scan);
    }

    #[test]
    fn status_roundtrip() {
        for s in [
            DownloadStatus::Queued,
            DownloadStatus::Downloading,
            DownloadStatus::Paused,
            DownloadStatus::Completed,
            DownloadStatus::Failed,
        ] {
            assert_eq!(DownloadStatus::parse(s.as_str()), Some(s));
        }
    }
}
