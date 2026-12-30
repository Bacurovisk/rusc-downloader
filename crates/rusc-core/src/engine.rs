//! Motor de download: fila, agendamento e transferência multi-conexão.
//!
//! Fluxo de um download:
//! 1. `add` grava o pedido no SQLite com status `queued`.
//! 2. O agendador inicia downloads de cada fila, na ordem dela, até o limite
//!    de simultâneos da fila, e só se a fila estiver "aberta" (sem
//!    agendamento, dentro do horário dela ou com "Iniciar agora").
//! 3. Na primeira execução o servidor é sondado; se aceitar `Range`, o
//!    arquivo `.rusc-part` é **pré-alocado** no tamanho final e dividido em
//!    segmentos, cada um baixado por uma conexão que grava direto na sua
//!    posição do arquivo.
//! 4. A cada poucos segundos os dados são sincronizados no disco e só então
//!    o progresso de cada segmento é salvo no banco (checkpoint).
//! 5. Ao terminar, o `.rusc-part` é renomeado (operação instantânea, sem
//!    copiar nem montar partes) e recebe o Mark-of-the-Web (ver [`crate::mark`]).
//! 6. Se o usuário quiser, o arquivo pronto é verificado com o Microsoft
//!    Defender (ver [`crate::defender`]), um de cada vez.
//!
//! Quando uma fila termina, ela pode suspender, hibernar ou desligar o PC,
//! depois de uma contagem regressiva que dá para cancelar (ver [`FinishState`]).
//!
//! Vídeos (yt-dlp) seguem a mesma fila, mas quem transfere é o processo externo
//! (ver [`crate::video`]); só começam quando os componentes existem.

use anyhow::{Context, Result, anyhow, bail};
use futures_util::StreamExt;
use reqwest::{Client, StatusCode, Url, header};
use rusc_i18n::t;
use rusc_ipc::{
    AddDownload, AppUpdate, DownloadId, DownloadInfo, DownloadStatus, Event, FinishAction,
    FinishCountdown, FinishInfo, MAIN_QUEUE, MoveTo, QueueConfig, QueueId, QueueInfo, Rule,
    ScanState, Settings, SettingsPatch, ToolProgress, ToolUpdate, ToolsInfo, UpdateCheck,
    VideoQuality,
};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::broadcast;
use tokio::task::{JoinHandle, JoinSet};
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

use crate::antivirus;
use crate::clipboard;
use crate::defender;
use crate::fileio;
use crate::http;
use crate::local::Pairing;
use crate::mark;
use crate::photos;
use crate::plugins::{Network, Plugins};
use crate::ratelimit::RateLimiter;
use crate::rules;
use crate::segment::{self, Segment};
use crate::store::{
    BY_PLUGINS, BY_RULES_DIR, BY_RULES_QUEUE, DownloadRow, NewDownload, ProbeUpdate, QueueRow,
    Store,
};
use crate::tools::{self, Tool, Tools};
use crate::update::{self, Updater};
use crate::video;

/// Máximo de conexões por download.
pub const MAX_CONNECTIONS: u32 = 32;
/// Tentativas seguidas sem progresso antes de desistir de um segmento.
const MAX_RETRIES: u32 = 8;
/// Buffer de escrita por conexão (mantém o uso de RAM baixo).
const WRITE_BUF: usize = 128 * 1024;
/// Intervalo de atualização de progresso/velocidade para os clientes.
const TICK: Duration = Duration::from_secs(1);
/// A cada quantos ticks fazer checkpoint (fsync + SQLite).
const CHECKPOINT_EVERY: u32 = 3;
/// Espera máxima do agendador entre duas conferências dos horários, mesmo sem
/// início/fim à vista. Protege contra mudança do relógio do Windows (ajuste
/// manual, horário de verão) e contra o PC voltar da suspensão.
const SCHEDULE_MAX_SLEEP: Duration = Duration::from_secs(5 * 60);
/// Folga ao acordar no início/fim de um horário: garante que o relógio já
/// virou o minuto quando a conferência rodar.
const SCHEDULE_MARGIN: Duration = Duration::from_millis(250);
/// Primeira procura por versões novas (do Rusc e dos componentes): logo depois de abrir,
/// sem disputar com a inicialização.
const UPDATE_FIRST_CHECK: Duration = Duration::from_secs(10);
/// Depois, uma vez por dia (há quem nunca desligue o PC).
const UPDATE_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
/// Sem internet ou sem componentes: tenta de novo em uma hora.
const UPDATE_RETRY: Duration = Duration::from_secs(60 * 60);
/// Contagem regressiva antes de suspender, hibernar ou desligar o PC.
const FINISH_COUNTDOWN: u32 = 60;
/// Limite de downloads simultâneos por fila.
pub const MAX_PER_QUEUE: u32 = 20;
/// Maior valor aceito para o limite total (todas as filas).
pub const MAX_TOTAL: u32 = 100;
/// Tamanho máximo do nome de uma fila (em caracteres).
const MAX_QUEUE_NAME: usize = 40;

/// Relógio local: (dia da semana com 0 = segunda, minutos desde a
/// meia-noite, segundos dentro do minuto).
pub type Clock = Arc<dyn Fn() -> (u8, u16, u8) + Send + Sync>;

/// Hora local do sistema.
fn local_clock() -> (u8, u16, u8) {
    use chrono::{Datelike, Timelike};
    let now = chrono::Local::now();
    (
        now.weekday().num_days_from_monday() as u8,
        (now.hour() * 60 + now.minute()) as u16,
        now.second().min(59) as u8,
    )
}

/// Executa a ação no PC (na prática, [`crate::power::run`]).
type Power = Arc<dyn Fn(FinishAction) -> Result<()> + Send + Sync>;

/// Pergunta ao usuário se a extensão pode mandar downloads (na cópia da loja).
type AskPairing = Arc<dyn Fn(Engine, Pairing) + Send + Sync>;

/// Ação ao terminar uma fila.
///
/// Uma fila terminou quando concluiu algum download e não tem mais nada
/// esperando nem baixando. A ação só começa quando as outras filas também não
/// têm nada em andamento, para não interromper ninguém.
#[derive(Default)]
struct FinishState {
    /// `None` = nunca age (testes).
    power: Option<Power>,
    /// Contagem mais curta (testes).
    seconds: Option<u32>,
    /// Filas que concluíram algum download desde a última ação (ou desde que
    /// alguém a cancelou).
    worked: HashSet<QueueId>,
    countdown: Option<FinishCountdown>,
    /// Encerra a tarefa da contagem atual.
    timer: CancellationToken,
    error: Option<(FinishAction, String)>,
}

impl FinishState {
    fn info(&self) -> FinishInfo {
        FinishInfo {
            countdown: self.countdown.clone(),
            error: self.error.clone(),
        }
    }

    fn stop_countdown(&mut self) -> bool {
        self.timer.cancel();
        self.countdown.take().is_some()
    }
}

/// Estado do horário de uma fila, guardado entre as verificações.
#[derive(Debug, Clone, Copy, Default)]
struct Gate {
    /// Resultado da última verificação do horário.
    scheduled_open: bool,
    /// "Iniciar agora": aberta até o horário mudar de estado.
    forced: bool,
    /// O horário da fila foi alterado: cancela o "Iniciar agora" na próxima verificação.
    reset: bool,
}

/// Handle clonável para o motor.
#[derive(Clone)]
pub struct Engine {
    inner: Arc<Inner>,
}

struct Inner {
    store: Arc<Store>,
    client: Client,
    limiter: Arc<RateLimiter>,
    settings: Mutex<Settings>,
    active: Mutex<HashMap<DownloadId, Active>>,
    events: broadcast::Sender<Event>,
    shutting_down: AtomicBool,
    /// Serializa a escolha de nomes: dois downloads com o mesmo nome
    /// sugerido não podem pegar o mesmo "arquivo (1).ext".
    naming: Mutex<()>,
    gates: Mutex<HashMap<QueueId, Gate>>,
    clock: Mutex<Clock>,
    /// Encerra a tarefa que vigia os horários.
    stop: CancellationToken,
    /// Acorda a tarefa dos horários para recalcular quando dormir (fila
    /// criada, alterada ou excluída).
    reschedule: tokio::sync::Notify,
    /// Links já oferecidos pela área de transferência.
    recent_offers: Mutex<clipboard::Recent>,
    /// Oferta à espera da janela que está abrindo (entregue no `Hello` dela).
    pending_offer: Mutex<Option<(Instant, Event)>>,
    tools: Mutex<ToolsState>,
    app_update: Mutex<AppUpdateState>,
    /// `MpCmdRun.exe` a usar no lugar do que está instalado (testes).
    defender: Mutex<Option<PathBuf>>,
    /// Uma verificação por vez: o Defender já usa bastante disco e CPU.
    scanning: tokio::sync::Mutex<()>,
    finish: Mutex<FinishState>,
    /// `None` = esta cópia não usa a conexão local.
    ask_pairing: Mutex<Option<AskPairing>>,
    /// Regras automáticas, na ordem em que são conferidas.
    rules: Mutex<Vec<Rule>>,
    /// `None` = sem plugins (testes).
    plugins: Mutex<Option<Arc<Plugins>>>,
}

/// Componentes de vídeo e o que se sabe deles.
struct ToolsState {
    tools: Tools,
    /// Versões já consultadas, com o caminho a que se referem.
    versions: HashMap<Tool, (PathBuf, String)>,
    /// Versões mais novas publicadas, na última verificação.
    latest: HashMap<Tool, String>,
    check: UpdateCheck,
    installing: Option<ToolProgress>,
    error: Option<String>,
}

/// Versão do próprio Rusc.
#[derive(Default)]
struct AppUpdateState {
    /// `None` = nunca procura (testes).
    updater: Option<Updater>,
    /// Versão mais nova publicada, na última verificação.
    latest: Option<String>,
    check: UpdateCheck,
    installing: Option<ToolProgress>,
    error: Option<String>,
}

impl AppUpdateState {
    fn info(&self) -> AppUpdate {
        AppUpdate {
            current: update::CURRENT.to_owned(),
            latest: self
                .latest
                .clone()
                .filter(|v| tools::is_newer(v, update::CURRENT)),
            check: self.check,
            can_install: self.updater.as_ref().is_some_and(Updater::can_install),
            installing: self.installing.clone(),
            error: self.error.clone(),
        }
    }
}

impl ToolsState {
    /// Versão do componente em uso, se já foi consultada.
    fn current(&self, tool: Tool) -> Option<String> {
        let (path, version) = self.versions.get(&tool)?;
        (Some(path) == self.tools.program(tool).as_ref()).then(|| version.clone())
    }

    fn update_of(&self, tool: Tool) -> Option<ToolUpdate> {
        let current = self.current(tool)?;
        let latest = self.latest.get(&tool)?;
        tools::is_newer(latest, &current).then(|| ToolUpdate {
            name: tool.name().to_owned(),
            current,
            latest: latest.clone(),
        })
    }
}

/// Uma oferta que a janela não buscou nesse tempo é descartada (a janela não
/// abriu, por exemplo); não deve aparecer do nada mais tarde.
const OFFER_TTL: Duration = Duration::from_secs(60);

struct Active {
    queue_id: QueueId,
    cancel: CancellationToken,
    live: Arc<Live>,
    handle: Option<JoinHandle<()>>,
}

/// Contadores ao vivo de um download ativo.
#[derive(Default)]
struct Live {
    downloaded: AtomicU64,
    speed: AtomicU64,
    /// Tamanho total, quando só se sabe durante o download (vídeos). 0 = não se aplica.
    total: AtomicU64,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Engine {
    /// Configurações padrão (pasta Downloads do usuário, 3 simultâneos,
    /// 8 conexões, sem limite de velocidade).
    pub fn default_settings() -> Settings {
        Settings {
            download_dir: dirs::download_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .to_string_lossy()
                .into_owned(),
            max_concurrent: 3,
            default_connections: 8,
            speed_limit: 0,
            max_total: 0,
            clipboard_monitor: true,
            video_quality: VideoQuality::default(),
            defender_scan: false,
            update_check: true,
            browser_capture: true,
            language: String::new(),
        }
    }

    pub fn new(store: Store, client: Client, defaults: Settings) -> Result<Self> {
        let settings = store.load_settings(defaults)?;
        let rules = store.rules()?;
        let (events, _) = broadcast::channel(1024);
        Ok(Self {
            inner: Arc::new(Inner {
                limiter: Arc::new(RateLimiter::new(settings.speed_limit)),
                store: Arc::new(store),
                client,
                settings: Mutex::new(settings),
                active: Mutex::new(HashMap::new()),
                events,
                shutting_down: AtomicBool::new(false),
                naming: Mutex::new(()),
                gates: Mutex::new(HashMap::new()),
                clock: Mutex::new(Arc::new(local_clock)),
                stop: CancellationToken::new(),
                reschedule: tokio::sync::Notify::new(),
                recent_offers: Mutex::new(clipboard::Recent::default()),
                pending_offer: Mutex::new(None),
                tools: Mutex::new(ToolsState {
                    tools: Tools::new(std::env::temp_dir().join("rusc-tools")),
                    versions: HashMap::new(),
                    latest: HashMap::new(),
                    check: UpdateCheck::Never,
                    installing: None,
                    error: None,
                }),
                app_update: Mutex::new(AppUpdateState::default()),
                defender: Mutex::new(None),
                scanning: tokio::sync::Mutex::new(()),
                finish: Mutex::new(FinishState::default()),
                ask_pairing: Mutex::new(None),
                rules: Mutex::new(rules),
                plugins: Mutex::new(None),
            }),
        })
    }

    /// Recupera downloads interrompidos por queda e começa a fila.
    pub fn start(&self) -> Result<()> {
        let n = self.inner.store.recover_interrupted()?;
        if n > 0 {
            info!("{n} download(s) interrompido(s) voltaram para a fila");
        }
        self.inner.store.clear_failed_scans()?;
        // Verificações que o encerramento interrompeu.
        for row in self.inner.store.list()? {
            if row.scan == Some(ScanState::Scanning) {
                self.inner.spawn_scan(row.id);
            }
        }
        self.inner.refresh_gates();
        self.inner.schedule();
        let updates = self.clone();
        tokio::spawn(async move { updates.watch_updates().await });
        let app = self.clone();
        tokio::spawn(async move { app.watch_app_update().await });
        let this = self.clone();
        // Dorme até o próximo início ou fim de horário de alguma fila (no
        // máximo `SCHEDULE_MAX_SLEEP`); acorda antes se uma fila mudar.
        tokio::spawn(async move {
            loop {
                let wait = this.inner.until_next_boundary();
                tokio::select! {
                    _ = this.inner.stop.cancelled() => break,
                    _ = this.inner.reschedule.notified() => {}
                    _ = tokio::time::sleep(wait) => this.check_schedules().await,
                }
            }
        });
        Ok(())
    }

    /// Usa outro programa no lugar do `MpCmdRun.exe` (para testes).
    #[doc(hidden)]
    pub fn set_defender(&self, exe: PathBuf) {
        *lock(&self.inner.defender) = Some(exe);
    }

    /// Liga a ação ao terminar uma fila (antes de [`Engine::start`]).
    pub fn set_power(&self, run: impl Fn(FinishAction) -> Result<()> + Send + Sync + 'static) {
        lock(&self.inner.finish).power = Some(Arc::new(run));
    }

    /// Define como perguntar ao usuário antes de conectar um navegador.
    pub fn set_ask_pairing(&self, ask: impl Fn(Engine, Pairing) + Send + Sync + 'static) {
        *lock(&self.inner.ask_pairing) = Some(Arc::new(ask));
    }

    /// Pede ao usuário para conectar um navegador. Volta logo; a resposta dele
    /// chega depois, por [`Engine::pair`].
    pub fn ask_pairing(&self, pairing: Pairing) -> Result<()> {
        let ask = lock(&self.inner.ask_pairing).clone();
        match ask {
            Some(ask) => ask(self.clone(), pairing),
            None => bail!(t!("esta cópia do Rusc não usa a conexão local")),
        }
        Ok(())
    }

    pub(crate) fn local_keys(&self) -> Result<Vec<String>> {
        self.inner.store.local_keys()
    }

    pub(crate) fn save_local_keys(&self, keys: &[String]) -> Result<()> {
        self.inner.store.save_local_keys(keys)
    }

    /// Troca a duração da contagem regressiva (para testes).
    #[doc(hidden)]
    pub fn set_finish_countdown(&self, seconds: u32) {
        lock(&self.inner.finish).seconds = Some(seconds);
    }

    /// Liga os plugins (antes de [`Engine::start`]): onde eles ficam e o
    /// programa que os roda.
    pub fn set_plugins(&self, dir: PathBuf, runner: PathBuf, network: Network) -> Result<()> {
        let plugins = Plugins::new(
            dir,
            runner,
            self.inner.store.clone(),
            self.inner.events.clone(),
            network,
        )?;
        *lock(&self.inner.plugins) = Some(Arc::new(plugins));
        Ok(())
    }

    pub fn plugins(&self) -> Result<Arc<Plugins>> {
        self.inner
            .plugins()
            .with_context(|| t!("os plugins não estão ligados"))
    }

    pub fn finish_info(&self) -> FinishInfo {
        lock(&self.inner.finish).info()
    }

    /// Cancela a contagem regressiva ou dispensa o erro. As filas que já
    /// terminaram só voltam a agir depois de concluir outro download.
    pub fn cancel_finish(&self) -> FinishInfo {
        let info = {
            let mut state = lock(&self.inner.finish);
            if state.stop_countdown() {
                info!("ação ao terminar a fila cancelada");
                state.worked.clear();
            }
            state.error = None;
            state.info()
        };
        self.inner.emit_finish(info.clone());
        info
    }

    /// Antivírus que está no lugar do Defender, se houver.
    pub async fn replacing_defender(&self) -> Option<String> {
        self.inner.replacing_defender().await
    }

    /// Verifica um download concluído com o Defender, em segundo plano. O
    /// resultado chega em [`Event::DownloadUpdated`].
    pub fn scan(&self, id: DownloadId) -> Result<DownloadInfo> {
        let row = self.inner.row(id)?;
        if row.status != DownloadStatus::Completed {
            bail!(t!("só dá para verificar downloads concluídos"));
        }
        if row.scan != Some(ScanState::Scanning) {
            self.inner.store.set_scan(id, &ScanState::Scanning)?;
            self.inner.emit_update(id);
            self.inner.spawn_scan(id);
        }
        self.get(id)
    }

    /// Troca o relógio usado pelo agendador (para testes).
    #[doc(hidden)]
    pub fn set_clock(&self, clock: Clock) {
        *lock(&self.inner.clock) = clock;
        self.inner.reschedule.notify_one();
    }

    /// Quanto o agendador vai dormir agora (para testes e diagnósticos).
    #[doc(hidden)]
    pub fn schedule_wait(&self) -> Duration {
        self.inner.until_next_boundary()
    }

    /// Confere os horários das filas: abre as que entraram no horário e, nas
    /// que saíram, devolve para a fila os downloads em andamento (eles
    /// continuam de onde pararam no próximo horário). Roda sozinho no início e
    /// no fim de cada horário.
    pub async fn check_schedules(&self) {
        let closed = self.inner.refresh_gates();
        for q in closed {
            self.inner.requeue_active_of(q).await;
        }
        self.inner.schedule();
    }

    pub fn queues(&self) -> Result<Vec<QueueInfo>> {
        Ok(self
            .inner
            .store
            .queues()?
            .iter()
            .map(|q| self.inner.queue_info(q))
            .collect())
    }

    pub fn queue(&self, id: QueueId) -> Result<QueueInfo> {
        let q = self.inner.queue_row(id)?;
        Ok(self.inner.queue_info(&q))
    }

    pub async fn add_queue(&self, config: QueueConfig) -> Result<QueueInfo> {
        let config = self.inner.validate_queue(None, config)?;
        let id = self.inner.store.insert_queue(&config)?;
        info!("fila {id} (\"{}\") criada", config.name);
        self.after_queue_change(id).await
    }

    pub async fn update_queue(&self, id: QueueId, config: QueueConfig) -> Result<QueueInfo> {
        let old = self.inner.queue_row(id)?;
        let config = self.inner.validate_queue(Some(id), config)?;
        self.inner.store.update_queue(id, &config)?;
        if old.schedule != config.schedule {
            // Horário novo: "Iniciar agora" deixa de valer.
            if let Some(g) = lock(&self.inner.gates).get_mut(&id) {
                g.reset = true;
            }
        }
        if id == MAIN_QUEUE {
            let settings = {
                let mut s = lock(&self.inner.settings);
                s.max_concurrent = config.max_concurrent;
                s.clone()
            };
            let _ = self.inner.events.send(Event::SettingsChanged { settings });
        }
        self.after_queue_change(id).await
    }

    /// Recalcula o horário, avisa os clientes e reorganiza os downloads.
    async fn after_queue_change(&self, id: QueueId) -> Result<QueueInfo> {
        self.inner.reschedule.notify_one();
        self.check_schedules().await;
        let info = self.queue(id)?;
        let _ = self.inner.events.send(Event::QueueChanged {
            queue: info.clone(),
        });
        Ok(info)
    }

    /// Exclui a fila; os downloads dela vão para o fim da Principal.
    pub async fn remove_queue(&self, id: QueueId) -> Result<()> {
        self.inner.queue_row(id)?;
        let moved = self.inner.store.delete_queue(id)?;
        lock(&self.inner.gates).remove(&id);
        {
            let mut active = lock(&self.inner.active);
            for d in &moved {
                if let Some(a) = active.get_mut(d) {
                    a.queue_id = MAIN_QUEUE;
                }
            }
        }
        // As regras seguem os downloads: passam a apontar para a Principal.
        let mut rules = self.rules();
        if rules.iter().any(|r| r.queue_id == Some(id)) {
            for r in rules.iter_mut().filter(|r| r.queue_id == Some(id)) {
                r.queue_id = Some(MAIN_QUEUE);
            }
            self.save_rules(rules)?;
        }
        let _ = self.inner.events.send(Event::QueueRemoved { id });
        for d in moved {
            self.inner.emit_update(d);
        }
        // A Principal pode estar fora do horário.
        self.inner.reschedule.notify_one();
        self.check_schedules().await;
        Ok(())
    }

    pub fn rules(&self) -> Vec<Rule> {
        lock(&self.inner.rules).clone()
    }

    /// Troca as regras automáticas. Os downloads que já estão na lista ficam onde estão.
    pub fn set_rules(&self, rules: Vec<Rule>) -> Result<Vec<Rule>> {
        let queues: Vec<QueueId> = self.inner.store.queues()?.iter().map(|q| q.id).collect();
        self.save_rules(rules::validate(rules, &queues)?)
    }

    fn save_rules(&self, list: Vec<Rule>) -> Result<Vec<Rule>> {
        self.inner.store.set_rules(&list)?;
        *lock(&self.inner.rules) = list.clone();
        let _ = self.inner.events.send(Event::RulesChanged {
            rules: list.clone(),
        });
        Ok(list)
    }

    /// Abre uma fila agendada fora do horário. Vale até o horário dela mudar
    /// de estado (próximo início ou próximo fim).
    pub fn start_queue_now(&self, id: QueueId) -> Result<QueueInfo> {
        self.inner.queue_row(id)?;
        self.inner.refresh_gates();
        lock(&self.inner.gates).entry(id).or_default().forced = true;
        self.inner.schedule();
        let info = self.queue(id)?;
        let _ = self.inner.events.send(Event::QueueChanged {
            queue: info.clone(),
        });
        Ok(info)
    }

    /// Move o download para o fim de outra fila.
    pub async fn move_to_queue(&self, id: DownloadId, queue_id: QueueId) -> Result<DownloadInfo> {
        let row = self.inner.row(id)?;
        self.inner.queue_row(queue_id)?;
        if row.queue_id != queue_id {
            self.inner.store.set_queue(id, queue_id)?;
            let still_active = {
                let mut active = lock(&self.inner.active);
                match active.get_mut(&id) {
                    Some(a) => {
                        a.queue_id = queue_id;
                        true
                    }
                    None => false,
                }
            };
            // Foi para uma fila fora do horário: espera lá.
            if still_active && !self.inner.is_open(queue_id) {
                self.inner.requeue(id).await;
            }
            self.inner.emit_update(id);
            self.inner.schedule();
        }
        self.get(id)
    }

    /// Reordena o download dentro da fila dele.
    pub fn reorder(&self, id: DownloadId, to: MoveTo) -> Result<DownloadInfo> {
        self.inner.row(id)?;
        for changed in self.inner.store.reorder(id, to)? {
            if changed != id {
                self.inner.emit_update(changed);
            }
        }
        self.inner.emit_update(id);
        self.get(id)
    }

    /// Para tudo salvando o progresso. Os downloads ativos ficam marcados
    /// como `downloading` e serão retomados na próxima inicialização.
    pub async fn shutdown(&self) {
        self.inner.shutting_down.store(true, Ordering::SeqCst);
        self.inner.stop.cancel();
        let actives: Vec<Active> = lock(&self.inner.active).drain().map(|(_, a)| a).collect();
        for a in &actives {
            a.cancel.cancel();
        }
        for mut a in actives {
            if let Some(h) = a.handle.take() {
                let _ = h.await;
            }
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.inner.events.subscribe()
    }

    pub fn settings(&self) -> Settings {
        lock(&self.inner.settings).clone()
    }

    pub fn list(&self) -> Result<Vec<DownloadInfo>> {
        let rows = self.inner.store.list()?;
        Ok(rows.iter().map(|r| self.inner.decorate(r)).collect())
    }

    pub fn get(&self, id: DownloadId) -> Result<DownloadInfo> {
        self.inner.info(id)?.ok_or_else(|| not_found(id))
    }

    pub fn add(&self, req: AddDownload) -> Result<DownloadInfo> {
        let url = validate_url(&req.url)?;
        let settings = self.settings();
        let chosen_dir = req.dir.filter(|d| !d.trim().is_empty());
        let file_name = req
            .file_name
            .filter(|n| !n.trim().is_empty())
            .map(|n| http::sanitize_file_name(&n))
            .unwrap_or_default();
        let connections = req
            .connections
            .unwrap_or(settings.default_connections)
            .clamp(1, MAX_CONNECTIONS);
        let status = if req.start_paused {
            DownloadStatus::Paused
        } else {
            DownloadStatus::Queued
        };
        // Com nome de arquivo (captura do navegador) o link já é o do arquivo.
        let video = req.video.or_else(|| {
            (file_name.is_empty() && (video::is_video_page(&url) || video::is_social_post(&url)))
                .then_some(settings.video_quality)
        });
        // As regras só decidem o que o pedido não trouxe. Se o nome ainda vai ser
        // descoberto, a fila é um palpite pelo link e a decisão final (com a
        // pasta) fica para quando o servidor responder.
        let known = !file_name.is_empty() || video.is_some();
        let rule = {
            let guess = http::filename_from_url(&url).unwrap_or_default();
            let name = if known { &file_name } else { &guess };
            rules::find(
                &lock(&self.inner.rules),
                url.as_str(),
                req.referrer.as_deref(),
                name,
                video,
            )
            .cloned()
        };
        let mut by_rules = 0;
        let dir = match (chosen_dir, &rule) {
            (Some(d), _) => d,
            (None, Some(r)) if known => rules::join(&settings.download_dir, &r.folder),
            (None, _) => {
                by_rules |= BY_RULES_DIR;
                settings.download_dir
            }
        };
        let queue_id = req.queue_id.unwrap_or_else(|| {
            by_rules |= BY_RULES_QUEUE;
            rule.and_then(|r| r.queue_id).unwrap_or(MAIN_QUEUE)
        });
        if known {
            by_rules = 0;
        } else if self.inner.plugins().is_some_and(|p| p.wants(&url)) {
            by_rules |= BY_PLUGINS;
        }
        self.inner.queue_row(queue_id)?;
        let id = self.inner.store.insert(&NewDownload {
            url: url.to_string(),
            referrer: req.referrer.filter(|r| !r.is_empty()),
            cookies: req.cookies.filter(|c| !c.trim().is_empty()),
            user_agent: req.user_agent.filter(|u| !u.trim().is_empty()),
            dir,
            file_name,
            connections,
            status,
            queue_id,
            video,
            by_rules,
        })?;
        let info = self.get(id)?;
        let _ = self.inner.events.send(Event::DownloadAdded {
            download: info.clone(),
        });
        self.inner.schedule();
        Ok(info)
    }

    pub async fn pause(&self, id: DownloadId) -> Result<DownloadInfo> {
        let row = self.inner.row(id)?;
        if matches!(
            row.status,
            DownloadStatus::Queued | DownloadStatus::Downloading
        ) {
            self.inner
                .store
                .set_status(id, DownloadStatus::Paused, None)?;
            self.inner.forget_finished()?;
            self.inner.stop_active(id).await;
            self.inner.emit_update(id);
        }
        self.get(id)
    }

    /// Pausa tudo o que está baixando ou na fila. Devolve quantos foram pausados.
    pub async fn pause_all(&self) -> Result<usize> {
        let mut ids: Vec<(bool, DownloadId)> = self
            .inner
            .store
            .list()?
            .into_iter()
            .filter(|r| {
                matches!(
                    r.status,
                    DownloadStatus::Queued | DownloadStatus::Downloading
                )
            })
            .map(|r| (r.status == DownloadStatus::Downloading, r.id))
            .collect();
        // Fila primeiro: assim, ao parar os ativos, o agendador não puxa
        // outro da fila para o lugar deles.
        ids.sort_unstable();
        for &(_, id) in &ids {
            self.pause(id).await?;
        }
        Ok(ids.len())
    }

    /// Retoma todos os pausados (os que falharam continuam parados, para o
    /// usuário ver o erro). Devolve quantos voltaram para a fila.
    pub fn resume_all(&self) -> Result<usize> {
        let ids: Vec<DownloadId> = self
            .inner
            .store
            .list()?
            .into_iter()
            .filter(|r| r.status == DownloadStatus::Paused)
            .map(|r| r.id)
            .collect();
        for &id in &ids {
            self.inner
                .store
                .set_status(id, DownloadStatus::Queued, None)?;
            self.inner.emit_update(id);
        }
        self.inner.schedule();
        Ok(ids.len())
    }

    /// Envia um evento avulso a todos os clientes (ex.: [`Event::ShowWindow`]).
    pub fn notify(&self, event: Event) {
        let _ = self.inner.events.send(event);
    }

    pub fn resume(&self, id: DownloadId) -> Result<DownloadInfo> {
        let row = self.inner.row(id)?;
        if row.status.is_resumable_by_user() {
            self.inner
                .store
                .set_status(id, DownloadStatus::Queued, None)?;
            self.inner.emit_update(id);
            self.inner.schedule();
        }
        self.get(id)
    }

    /// Remove da lista. O `.rusc-part` sempre é apagado (sem o estado no
    /// banco ele não serve para nada); o arquivo final só com `delete_file`.
    pub async fn remove(&self, id: DownloadId, delete_file: bool) -> Result<()> {
        let row = self.inner.row(id)?;
        self.inner
            .store
            .set_status(id, DownloadStatus::Paused, None)?;
        if matches!(
            row.status,
            DownloadStatus::Queued | DownloadStatus::Downloading
        ) {
            self.inner.forget_finished()?;
        }
        self.inner.stop_active(id).await;
        self.inner.store.delete(id)?;
        let _ = self.inner.events.send(Event::DownloadRemoved { id });
        if row.video.is_some() {
            let work = video::work_dir(Path::new(&row.dir), id);
            tokio::task::spawn_blocking(move || {
                if let Err(e) = tools::remove_dir(&work) {
                    warn!("não foi possível apagar {}: {e}", work.display());
                }
            })
            .await?;
        }
        if !row.file_name.is_empty() {
            let final_path = Path::new(&row.dir).join(&row.file_name);
            remove_if_exists(&fileio::part_path(&final_path)).await;
            if delete_file && row.status == DownloadStatus::Completed {
                if row.video.is_some() && final_path.is_dir() {
                    tokio::task::spawn_blocking(move || {
                        if let Err(e) = remove_post(&final_path) {
                            warn!("não foi possível apagar {}: {e}", final_path.display());
                        }
                    })
                    .await?;
                } else {
                    remove_if_exists(&final_path).await;
                }
            }
        }
        Ok(())
    }

    /// "Atualizar link": troca a URL mantendo o progresso. Recusa se o novo
    /// link apontar para um arquivo de tamanho diferente.
    pub async fn refresh_url(&self, id: DownloadId, new_url: &str) -> Result<DownloadInfo> {
        let url = validate_url(new_url)?;
        let row = self.inner.row(id)?;
        if row.status == DownloadStatus::Completed {
            bail!(t!("o download já foi concluído"));
        }
        let was_running = matches!(
            row.status,
            DownloadStatus::Queued | DownloadStatus::Downloading
        );
        self.inner
            .store
            .set_status(id, DownloadStatus::Paused, None)?;
        self.inner.stop_active(id).await;

        // Vídeo: o link é de uma página; quem o confere é o yt-dlp, ao baixar.
        let check = async {
            if row.video.is_some() {
                return Ok(http::Probe::default());
            }
            let probe = http::probe(&self.inner.client, url.as_str(), &row.origin())
                .await
                .with_context(|| t!("o novo link não respondeu"))?;
            if let Some(old) = row.total_size {
                if probe.total_size != Some(old) {
                    bail!(t!(
                        "o novo link parece ser outro arquivo (tamanho {new} em vez de {old} bytes)",
                        new = probe
                            .total_size
                            .map_or_else(|| t!("desconhecido"), |t| t.to_string()),
                        old
                    ));
                }
            }
            if row.resumable && !probe.ranges {
                bail!(t!("o novo link não permite retomar de onde parou"));
            }
            Ok(probe)
        };
        let probe = match check.await {
            Ok(p) => p,
            Err(e) => {
                // Volta ao estado anterior para o usuário não perder a fila.
                if was_running {
                    self.inner
                        .store
                        .set_status(id, DownloadStatus::Queued, None)?;
                    self.inner.schedule();
                } else {
                    self.inner
                        .store
                        .set_status(id, row.status, row.error.as_deref())?;
                }
                self.inner.emit_update(id);
                return Err(e);
            }
        };
        self.inner.store.update_url(
            id,
            url.as_str(),
            probe.etag.as_deref(),
            probe.last_modified.as_deref(),
        )?;
        let next = if was_running || row.status == DownloadStatus::Failed {
            DownloadStatus::Queued
        } else {
            row.status
        };
        self.inner.store.set_status(id, next, None)?;
        self.inner.emit_update(id);
        self.inner.schedule();
        self.get(id)
    }

    /// Texto novo na área de transferência. Se for um link de arquivo que
    /// ainda não foi oferecido nem está na lista, avisa a janela aberta (ou
    /// guarda a oferta para a janela que vai abrir) e devolve a oferta.
    /// Nada é baixado sem o usuário confirmar.
    pub fn offer_clipboard(&self, text: &str) -> Option<clipboard::Offer> {
        if !lock(&self.inner.settings).clipboard_monitor {
            return None;
        }
        let offer = clipboard::offer_for(text)?;
        if !lock(&self.inner.recent_offers).insert(&offer.url) {
            return None;
        }
        match self.inner.store.has_url(&offer.url) {
            Ok(false) => {}
            Ok(true) => return None,
            Err(e) => {
                warn!("falha ao consultar o banco: {e:#}");
                return None;
            }
        }
        let event = Event::ClipboardOffer {
            url: offer.url.clone(),
            file_name: offer.file_name.clone(),
            video: offer.video,
        };
        if crate::server::ui_connected() {
            let _ = self.inner.events.send(event);
        } else {
            *lock(&self.inner.pending_offer) = Some((Instant::now(), event));
        }
        Some(offer)
    }

    /// Oferta guardada para a janela que acabou de se conectar.
    pub fn take_pending_offer(&self) -> Option<Event> {
        lock(&self.inner.pending_offer)
            .take()
            .filter(|(at, _)| at.elapsed() < OFFER_TTL)
            .map(|(_, e)| e)
    }

    /// Define onde procurar e instalar os componentes de vídeo (antes de [`Engine::start`]).
    pub fn set_tools(&self, tools: Tools) {
        lock(&self.inner.tools).tools = tools;
    }

    /// Situação dos componentes. Consulta as versões instaladas uma vez, em
    /// segundo plano, e avisa os clientes quando souber.
    pub async fn tools_info(&self) -> ToolsInfo {
        let info = self.inner.tools_info();
        if info.ytdlp_version.is_none() && info.installing.is_none() {
            let inner = self.inner.clone();
            tokio::spawn(async move {
                if inner.refresh_versions().await {
                    inner.emit_tools();
                }
            });
        }
        info
    }

    /// Baixa os componentes que faltam (o usuário confirmou na janela).
    /// Continua em segundo plano; o andamento vai em [`Event::ToolsChanged`].
    pub fn install_tools(&self) -> Result<ToolsInfo> {
        let missing = lock(&self.inner.tools).tools.missing();
        self.start_install(missing)
    }

    /// Procura versões novas e, só se houver, baixa (o usuário pediu na
    /// janela). Continua em segundo plano, como [`Engine::install_tools`].
    pub fn update_tools(&self) -> Result<ToolsInfo> {
        if lock(&self.inner.tools).installing.is_some() {
            bail!(t!("já há uma instalação em andamento"));
        }
        let this = self.clone();
        tokio::spawn(async move {
            if !this.check_updates().await {
                return;
            }
            let list = this.inner.outdated();
            if list.is_empty() {
                return;
            }
            let started = if this.inner.video_running() {
                Err(anyhow!(t!(
                    "pause os vídeos em andamento antes de atualizar"
                )))
            } else {
                this.start_install(list)
            };
            if let Err(e) = started {
                lock(&this.inner.tools).error = Some(format!("{e:#}"));
                this.inner.emit_tools();
            }
        });
        Ok(self.inner.tools_info())
    }

    /// Pergunta ao GitHub se há versões novas dos componentes instalados, sem
    /// baixar nada. `false` se não deu para saber.
    pub async fn check_updates(&self) -> bool {
        let inner = &self.inner;
        let tools = {
            let mut state = lock(&inner.tools);
            state.check = UpdateCheck::Checking;
            state.error = None;
            state.tools.clone()
        };
        inner.emit_tools();
        inner.refresh_versions().await;
        let mut ok = true;
        for tool in Tool::UPDATABLE {
            // O Deno do PC é de quem o instalou. Já um yt-dlp velho para de
            // funcionar, então vale avisar mesmo que não seja o nosso.
            if tool != Tool::YtDlp && !tools.is_own(tool) {
                continue;
            }
            match tools.latest_version(tool).await {
                Ok(v) => {
                    lock(&inner.tools).latest.insert(tool, v);
                }
                Err(e) => {
                    warn!("falha ao verificar a versão do {}: {e:#}", tool.name());
                    ok = false;
                }
            }
        }
        lock(&inner.tools).check = if ok {
            UpdateCheck::Done
        } else {
            UpdateCheck::Failed
        };
        inner.emit_tools();
        ok
    }

    /// Verificação automática: ao abrir o Rusc e depois uma vez por dia.
    async fn watch_updates(&self) {
        let mut wait = UPDATE_FIRST_CHECK;
        loop {
            tokio::select! {
                _ = self.inner.stop.cancelled() => return,
                _ = tokio::time::sleep(wait) => {}
            }
            let (installed, busy) = {
                let state = lock(&self.inner.tools);
                (
                    state.tools.program(Tool::YtDlp).is_some(),
                    state.installing.is_some(),
                )
            };
            // Quem não usa vídeo não precisa de nenhuma consulta.
            wait = if !installed || busy {
                UPDATE_RETRY
            } else if self.check_updates().await {
                UPDATE_INTERVAL
            } else {
                UPDATE_RETRY
            };
        }
    }

    fn start_install(&self, list: Vec<Tool>) -> Result<ToolsInfo> {
        if !lock(&self.inner.tools).tools.installable() {
            bail!(t!(
                "a instalação automática dos componentes só existe no Windows"
            ));
        }
        let Some(&first) = list.first() else {
            return Ok(self.inner.tools_info());
        };
        let tools = {
            let mut state = lock(&self.inner.tools);
            if state.installing.is_some() {
                bail!(t!("já há uma instalação em andamento"));
            }
            // Enquanto isto existir, nenhum vídeo novo começa.
            state.installing = Some(ToolProgress {
                name: first.name().to_owned(),
                downloaded: 0,
                total: 0,
            });
            state.error = None;
            state.tools.clone()
        };
        let inner = self.inner.clone();
        tokio::spawn(async move {
            let result = tokio::select! {
                r = inner.install_all(&tools, &list) => r,
                _ = inner.stop.cancelled() => return,
            };
            inner.refresh_versions().await;
            {
                let mut state = lock(&inner.tools);
                state.installing = None;
                state.error = result.err().map(|e| {
                    warn!("{e:#}");
                    format!("{e:#}")
                });
            }
            inner.emit_tools();
            inner.schedule();
        });
        self.inner.emit_tools();
        Ok(self.inner.tools_info())
    }

    /// Define como procurar versões novas do Rusc (antes de [`Engine::start`]).
    pub fn set_updater(&self, updater: Updater) {
        lock(&self.inner.app_update).updater = Some(updater);
    }

    pub fn app_update(&self) -> AppUpdate {
        lock(&self.inner.app_update).info()
    }

    /// Pergunta ao GitHub se há versão nova do Rusc, sem baixar nada. `false`
    /// se não deu para saber.
    pub async fn check_app_update(&self) -> bool {
        let inner = &self.inner;
        let updater = {
            let mut state = lock(&inner.app_update);
            let Some(updater) = state.updater.clone() else {
                return false;
            };
            if state.installing.is_some() {
                return true;
            }
            state.check = UpdateCheck::Checking;
            state.error = None;
            updater
        };
        inner.emit_app_update();
        let result = updater.latest().await;
        let ok = result.is_ok();
        {
            let mut state = lock(&inner.app_update);
            match result {
                Ok(v) => {
                    state.latest = Some(v);
                    state.check = UpdateCheck::Done;
                }
                Err(e) => {
                    warn!("falha ao procurar versão nova do Rusc: {e:#}");
                    state.check = UpdateCheck::Failed;
                }
            }
        }
        inner.emit_app_update();
        ok
    }

    /// Verificação automática: ao abrir o Rusc e depois uma vez por dia.
    async fn watch_app_update(&self) {
        let mut wait = UPDATE_FIRST_CHECK;
        let mut first = true;
        loop {
            tokio::select! {
                _ = self.inner.stop.cancelled() => return,
                _ = tokio::time::sleep(wait) => {}
            }
            if std::mem::take(&mut first) {
                let state = lock(&self.inner.app_update);
                match &state.updater {
                    None => return,
                    // O instalador que acabou de atualizar o Rusc, se houver.
                    Some(u) if state.installing.is_none() => u.clean_up(),
                    Some(_) => {}
                }
            }
            wait = if self.settings().update_check && self.check_app_update().await {
                UPDATE_INTERVAL
            } else {
                UPDATE_RETRY
            };
        }
    }

    /// Baixa a versão nova do Rusc e abre o instalador (o usuário pediu na
    /// janela). Continua em segundo plano; o andamento vai em
    /// [`Event::AppUpdateChanged`].
    pub fn install_app_update(&self) -> Result<AppUpdate> {
        let (updater, version) = {
            let mut state = lock(&self.inner.app_update);
            if state.installing.is_some() {
                bail!(t!("a atualização já está em andamento"));
            }
            let version = state
                .info()
                .latest
                .with_context(|| t!("o Rusc já está na versão mais recente"))?;
            let updater = state
                .updater
                .clone()
                .filter(Updater::can_install)
                .with_context(|| t!("esta cópia do Rusc não se atualiza sozinha"))?;
            state.installing = Some(app_progress(&version, 0, 0));
            state.error = None;
            (updater, version)
        };
        let inner = self.inner.clone();
        tokio::spawn(async move {
            let result = tokio::select! {
                r = inner.run_app_update(&updater, &version) => r,
                // O instalador pediu para encerrar (ou o usuário saiu).
                _ = inner.stop.cancelled() => return,
            };
            {
                let mut state = lock(&inner.app_update);
                state.installing = None;
                state.error = result.err().map(|e| {
                    warn!("falha ao atualizar o Rusc: {e:#}");
                    format!("{e:#}")
                });
            }
            inner.emit_app_update();
        });
        self.inner.emit_app_update();
        Ok(self.app_update())
    }

    pub fn set_settings(&self, patch: SettingsPatch) -> Result<Settings> {
        let new = {
            let mut s = lock(&self.inner.settings);
            if let Some(d) = patch.download_dir.filter(|d| !d.trim().is_empty()) {
                s.download_dir = d;
            }
            if let Some(n) = patch.max_concurrent {
                s.max_concurrent = n.clamp(1, MAX_PER_QUEUE);
            }
            if let Some(n) = patch.default_connections {
                s.default_connections = n.clamp(1, MAX_CONNECTIONS);
            }
            if let Some(l) = patch.speed_limit {
                s.speed_limit = l;
            }
            if let Some(n) = patch.max_total {
                s.max_total = n.min(MAX_TOTAL);
            }
            if let Some(on) = patch.clipboard_monitor {
                s.clipboard_monitor = on;
            }
            if let Some(q) = patch.video_quality {
                s.video_quality = q;
            }
            if let Some(on) = patch.defender_scan {
                s.defender_scan = on;
            }
            if let Some(on) = patch.update_check {
                s.update_check = on;
            }
            if let Some(on) = patch.browser_capture {
                s.browser_capture = on;
            }
            if let Some(code) = &patch.language {
                s.language.clone_from(code);
            }
            s.clone()
        };
        self.inner.store.save_settings(&new)?;
        self.inner.limiter.set_rate(new.speed_limit);
        // Mesmo sem trocar: o usuário pode ter mexido no arquivo do idioma.
        if patch.language.is_some() {
            rusc_i18n::set_language(&new.language);
        }
        let _ = self.inner.events.send(Event::SettingsChanged {
            settings: new.clone(),
        });
        if let Ok(queue) = self.queue(MAIN_QUEUE) {
            let _ = self.inner.events.send(Event::QueueChanged { queue });
        }
        self.inner.schedule();
        Ok(new)
    }
}

fn app_progress(version: &str, downloaded: u64, total: u64) -> ToolProgress {
    ToolProgress {
        name: format!("Rusc Downloader {version}"),
        downloaded,
        total,
    }
}

fn not_found(id: DownloadId) -> anyhow::Error {
    anyhow!(t!("download {id} não encontrado", id))
}

fn validate_url(s: &str) -> Result<Url> {
    let url = Url::parse(s.trim()).with_context(|| t!("link inválido"))?;
    if !matches!(url.scheme(), "http" | "https") {
        bail!(t!(
            "só links http:// e https:// são suportados por enquanto"
        ));
    }
    Ok(url)
}

/// Repassa o andamento (baixados, total) no máximo duas vezes por segundo,
/// sem perder o último.
fn throttled(mut emit: impl FnMut(u64, u64)) -> impl FnMut(u64, u64) {
    let mut last: Option<Instant> = None;
    move |downloaded, total| {
        let done = total > 0 && downloaded == total;
        if done || last.is_none_or(|t| t.elapsed() >= TICK / 2) {
            last = Some(Instant::now());
            emit(downloaded, total);
        }
    }
}

async fn remove_if_exists(p: &Path) {
    match tokio::fs::remove_file(p).await {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => warn!("não foi possível apagar {}: {e}", p.display()),
    }
}

impl Inner {
    fn plugins(&self) -> Option<Arc<Plugins>> {
        lock(&self.plugins).clone()
    }

    /// Passa o link pelos plugins. Se um deles trocar, devolve o nome que ele
    /// deu (se deu). Só muda `row`: o banco guarda o link original até o
    /// servidor do novo responder.
    async fn apply_plugins(&self, row: &mut DownloadRow) -> Option<String> {
        let found = self.plugins()?.on_add(&row.url).await?;
        info!("o plugin \"{}\" trocou o link de {}", found.plugin, row.id);
        let old = std::mem::replace(&mut row.url, found.url.to_string());
        // Os cookies são do site em que o usuário estava.
        let host = Url::parse(&old)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned));
        if host.as_deref() != found.url.host_str() {
            row.cookies = None;
        }
        // As regras por site continuam valendo para a página que o usuário colou.
        row.referrer.get_or_insert(old);
        found.file_name
    }

    fn row(&self, id: DownloadId) -> Result<DownloadRow> {
        self.store.get(id)?.ok_or_else(|| not_found(id))
    }

    /// Decisão final das regras para um download que está começando, com o nome
    /// que o servidor deu. Resultado como em [`Store::apply_rules`].
    fn apply_rules(&self, row: &DownloadRow, name: &str) -> Result<Option<bool>> {
        let rule = {
            let rules = lock(&self.rules);
            rules::find(&rules, &row.url, row.referrer.as_deref(), name, None).cloned()
        };
        let folder = rule.as_ref().map_or("", |r| r.folder.as_str());
        let dir = if row.by_rules & BY_RULES_DIR != 0 {
            rules::join(&row.dir, folder)
        } else {
            row.dir.clone()
        };
        self.store
            .apply_rules(row.id, &dir, rule.and_then(|r| r.queue_id))
    }

    fn decorate(&self, row: &DownloadRow) -> DownloadInfo {
        match lock(&self.active).get(&row.id) {
            Some(a) => {
                let mut info = row.to_info(
                    Some(a.live.downloaded.load(Ordering::Relaxed)),
                    a.live.speed.load(Ordering::Relaxed),
                );
                let total = a.live.total.load(Ordering::Relaxed);
                if total > 0 {
                    info.total_size = Some(total);
                }
                info
            }
            None => row.to_info(None, 0),
        }
    }

    fn tools_info(&self) -> ToolsInfo {
        let state = lock(&self.tools);
        let missing = state.tools.missing();
        ToolsInfo {
            download_size: missing.iter().map(|t| t.approx_size()).sum(),
            missing: missing.iter().map(|t| t.name().to_owned()).collect(),
            ytdlp_version: state.current(Tool::YtDlp),
            updates: Tool::UPDATABLE
                .into_iter()
                .filter_map(|t| state.update_of(t))
                .collect(),
            check: state.check,
            installing: state.installing.clone(),
            error: state.error.clone(),
        }
    }

    fn emit_tools(&self) {
        let _ = self.events.send(Event::ToolsChanged {
            tools: self.tools_info(),
        });
    }

    fn emit_app_update(&self) {
        let update = lock(&self.app_update).info();
        let _ = self.events.send(Event::AppUpdateChanged { update });
    }

    /// Só volta se algo der errado: quando dá certo, o instalador encerra este
    /// processo antes de terminar.
    async fn run_app_update(&self, updater: &Updater, version: &str) -> Result<()> {
        info!("baixando o Rusc {version}");
        let progress = throttled(|downloaded, total| {
            lock(&self.app_update).installing = Some(app_progress(version, downloaded, total));
            self.emit_app_update();
        });
        let setup = updater.download(&self.client, version, progress).await?;
        info!("assinatura conferida; abrindo o instalador");
        let status = updater.launch(&setup)?.wait().await?;
        bail!(t!("o instalador terminou sem atualizar ({status})", status))
    }

    /// Pergunta as versões aos programas. `false` se não soube a do yt-dlp.
    async fn refresh_versions(&self) -> bool {
        for tool in Tool::UPDATABLE {
            let exe = lock(&self.tools).tools.program(tool);
            let Some(exe) = exe else { continue };
            let version = tools::version(&exe).await;
            let mut state = lock(&self.tools);
            match version {
                Some(v) => state.versions.insert(tool, (exe, v)),
                None => state.versions.remove(&tool),
            };
        }
        lock(&self.tools).current(Tool::YtDlp).is_some()
    }

    /// Componentes com versão nova conhecida.
    fn outdated(&self) -> Vec<Tool> {
        let state = lock(&self.tools);
        Tool::UPDATABLE
            .into_iter()
            .filter(|&t| state.update_of(t).is_some())
            .collect()
    }

    /// Há algum vídeo baixando (e, portanto, componentes em uso)?
    fn video_running(&self) -> bool {
        let active: Vec<DownloadId> = lock(&self.active).keys().copied().collect();
        active
            .into_iter()
            .any(|id| matches!(self.store.get(id), Ok(Some(r)) if r.video.is_some()))
    }

    async fn install_all(&self, tools: &Tools, list: &[Tool]) -> Result<()> {
        for &tool in list {
            info!("instalando {}", tool.name());
            let progress = throttled(|downloaded, total| {
                lock(&self.tools).installing = Some(ToolProgress {
                    name: tool.name().to_owned(),
                    downloaded,
                    total,
                });
                self.emit_tools();
            });
            tools
                .install(&self.client, tool, &tools.source(tool), progress)
                .await?;
        }
        Ok(())
    }

    /// Dá para baixar vídeos agora?
    fn video_ready(&self) -> bool {
        let state = lock(&self.tools);
        state.installing.is_none() && state.tools.find().is_some()
    }

    fn info(&self, id: DownloadId) -> Result<Option<DownloadInfo>> {
        Ok(self.store.get(id)?.map(|r| self.decorate(&r)))
    }

    fn emit_update(&self, id: DownloadId) {
        match self.info(id) {
            Ok(Some(download)) => {
                let _ = self.events.send(Event::DownloadUpdated { download });
            }
            Ok(None) => {}
            Err(e) => warn!("falha ao ler download {id}: {e:#}"),
        }
    }

    /// Cancela a tarefa ativa (se houver) e espera ela salvar o progresso.
    async fn stop_active(self: &Arc<Self>, id: DownloadId) {
        let entry = lock(&self.active).remove(&id);
        if let Some(mut a) = entry {
            a.cancel.cancel();
            if let Some(h) = a.handle.take() {
                let _ = h.await;
            }
            self.schedule();
        }
    }

    /// Verifica o arquivo (já marcado como `Scanning`) quando chegar a vez dele.
    fn spawn_scan(self: &Arc<Self>, id: DownloadId) {
        let inner = self.clone();
        tokio::spawn(async move {
            let result = tokio::select! {
                // Continua marcado: a verificação recomeça na próxima abertura.
                _ = inner.stop.cancelled() => return,
                r = inner.scan_file(id) => r,
            };
            let saved = result.and_then(|state| match state {
                Some(s) => inner.store.set_scan(id, &s),
                None => Ok(()),
            });
            if let Err(e) = saved {
                warn!("falha na verificação de {id}: {e:#}");
            }
            inner.emit_update(id);
            inner.review_finish();
        });
    }

    async fn replacing_defender(&self) -> Option<String> {
        if lock(&self.defender).is_some() {
            return None;
        }
        antivirus::replacing_defender().await
    }

    /// `None` se o download saiu da lista enquanto esperava.
    async fn scan_file(&self, id: DownloadId) -> Result<Option<ScanState>> {
        let _turn = self.scanning.lock().await;
        let Some(row) = self.store.get(id)? else {
            return Ok(None);
        };
        if let Some(other) = self.replacing_defender().await {
            return Ok(Some(ScanState::Failed {
                reason: t!(
                    "o Defender está desligado; quem protege este PC é o {other}",
                    other
                ),
            }));
        }
        let path = std::path::absolute(Path::new(&row.dir).join(&row.file_name))?;
        let exe = lock(&self.defender).clone().or_else(defender::find);
        let state = defender::scan(exe.as_deref(), &path).await;
        info!("verificação de {id} com o Defender: {state:?}");
        Ok(Some(state))
    }

    fn queue_row(&self, id: QueueId) -> Result<QueueRow> {
        self.store
            .queue(id)?
            .ok_or_else(|| anyhow!(t!("fila {id} não encontrada", id)))
    }

    fn now(&self) -> (u8, u16) {
        let (day, minute, _) = self.now_precise();
        (day, minute)
    }

    fn now_precise(&self) -> (u8, u16, u8) {
        let clock = lock(&self.clock).clone();
        clock()
    }

    /// Tempo até o próximo início ou fim de horário de alguma fila (mais uma
    /// pequena folga), limitado a `SCHEDULE_MAX_SLEEP`.
    fn until_next_boundary(&self) -> Duration {
        let (_, minute, second) = self.now_precise();
        let next = match self.store.queues() {
            Ok(queues) => queues
                .iter()
                .filter_map(|q| q.schedule.minutes_to_next_boundary(minute))
                .min(),
            Err(e) => {
                warn!("falha ao ler as filas: {e:#}");
                None
            }
        };
        let wait = next.map_or(SCHEDULE_MAX_SLEEP, |m| {
            Duration::from_secs((u64::from(m) * 60).saturating_sub(u64::from(second)))
        });
        wait.min(SCHEDULE_MAX_SLEEP) + SCHEDULE_MARGIN
    }

    fn queue_info(&self, q: &QueueRow) -> QueueInfo {
        let (day, minute) = self.now();
        let forced = lock(&self.gates).get(&q.id).is_some_and(|g| g.forced);
        QueueInfo {
            id: q.id,
            name: q.name.clone(),
            max_concurrent: q.max_concurrent,
            schedule: q.schedule,
            open: forced || q.schedule.is_open(day, minute),
            forced,
            on_finish: q.on_finish,
        }
    }

    fn is_open(&self, id: QueueId) -> bool {
        match self.store.queue(id) {
            Ok(Some(q)) => self.queue_info(&q).open,
            Ok(None) => false,
            Err(e) => {
                warn!("falha ao ler a fila {id}: {e:#}");
                false
            }
        }
    }

    /// Nome sem espaços nas pontas, único e não vazio; limites ajustados.
    fn validate_queue(&self, id: Option<QueueId>, mut c: QueueConfig) -> Result<QueueConfig> {
        c.name = c.name.trim().chars().take(MAX_QUEUE_NAME).collect();
        if c.name.is_empty() {
            bail!(t!("dê um nome para a fila"));
        }
        let dup = self
            .store
            .queues()?
            .iter()
            .any(|q| Some(q.id) != id && q.name.to_lowercase() == c.name.to_lowercase());
        if dup {
            bail!(t!("já existe uma fila chamada \"{name}\"", name = c.name));
        }
        c.max_concurrent = c.max_concurrent.clamp(1, MAX_PER_QUEUE);
        c.schedule = c.schedule.normalized();
        Ok(c)
    }

    /// Recalcula o horário de cada fila. Quando o horário muda de estado,
    /// "Iniciar agora" deixa de valer. Avisa os clientes das filas que
    /// abriram ou fecharam e devolve as que fecharam.
    fn refresh_gates(&self) -> Vec<QueueId> {
        let queues = match self.store.queues() {
            Ok(q) => q,
            Err(e) => {
                warn!("falha ao ler as filas: {e:#}");
                return Vec::new();
            }
        };
        let (day, minute) = self.now();
        let mut changed = Vec::new();
        let mut closed = Vec::new();
        {
            let mut gates = lock(&self.gates);
            gates.retain(|id, _| queues.iter().any(|q| q.id == *id));
            for q in &queues {
                let scheduled_open = q.schedule.is_open(day, minute);
                let gate = gates.entry(q.id).or_insert(Gate {
                    scheduled_open,
                    ..Gate::default()
                });
                let was_open = gate.scheduled_open || gate.forced;
                if gate.scheduled_open != scheduled_open || gate.reset {
                    gate.scheduled_open = scheduled_open;
                    gate.forced = false;
                    gate.reset = false;
                }
                let open = gate.scheduled_open || gate.forced;
                if open != was_open {
                    changed.push(q);
                    if !open {
                        closed.push(q.id);
                    }
                }
            }
        }
        for q in changed {
            let info = self.queue_info(q);
            info!(
                "fila \"{}\" {} pelo horário",
                info.name,
                if info.open { "aberta" } else { "fechada" }
            );
            let _ = self.events.send(Event::QueueChanged { queue: info });
        }
        closed
    }

    /// Fora do horário: devolve para a fila os downloads ativos dela.
    async fn requeue_active_of(self: &Arc<Self>, queue_id: QueueId) {
        let ids: Vec<DownloadId> = lock(&self.active)
            .iter()
            .filter(|(_, a)| a.queue_id == queue_id)
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            self.requeue(id).await;
        }
    }

    /// Para um download ativo e o deixa aguardando (não pausado).
    async fn requeue(self: &Arc<Self>, id: DownloadId) {
        if let Err(e) = self.store.set_status(id, DownloadStatus::Queued, None) {
            warn!("falha ao devolver {id} para a fila: {e:#}");
            return;
        }
        self.stop_active(id).await;
        self.emit_update(id);
    }

    /// Inicia o que couber e confere se alguma fila terminou.
    fn schedule(self: &Arc<Self>) {
        self.start_next();
        self.review_finish();
    }

    fn emit_finish(&self, finish: FinishInfo) {
        let _ = self.events.send(Event::FinishChanged { finish });
    }

    /// Alguém pausou ou removeu um download: há uma pessoa no PC. Esquece as
    /// filas sem nada pendente, para o PC não desligar por causa disso.
    fn forget_finished(&self) -> Result<()> {
        let mut state = lock(&self.finish);
        let busy = self.store.busy_queues()?;
        state.worked.retain(|q| busy.contains(q));
        Ok(())
    }

    /// Fila que terminou e a ação dela, se já dá para agir.
    fn finished_queue(&self, worked: &mut HashSet<QueueId>) -> Result<Option<QueueRow>> {
        let queues = self.store.queues()?;
        worked.retain(|id| {
            queues
                .iter()
                .any(|q| q.id == *id && q.on_finish != FinishAction::Nothing)
        });
        if worked.is_empty() || !lock(&self.active).is_empty() || self.store.has_scan_running()? {
            return Ok(None);
        }
        let queued = self.store.queued()?;
        // Algo está para começar em outra fila: espera também.
        let video_ready = queued.iter().any(|d| d.2) && self.video_ready();
        let about_to_start = queues
            .iter()
            .filter(|q| self.queue_info(q).open)
            .any(|q| queued.iter().any(|d| d.1 == q.id && (!d.2 || video_ready)));
        if about_to_start {
            return Ok(None);
        }
        Ok(queues
            .into_iter()
            .filter(|q| worked.contains(&q.id) && !queued.iter().any(|d| d.1 == q.id))
            .max_by_key(|q| q.on_finish))
    }

    /// Começa, troca ou desiste da contagem regressiva conforme o estado das
    /// filas. Pode ser chamada a qualquer momento.
    fn review_finish(self: &Arc<Self>) {
        if self.shutting_down.load(Ordering::SeqCst) {
            return;
        }
        let info = {
            let mut state = lock(&self.finish);
            if state.power.is_none() || (state.worked.is_empty() && state.countdown.is_none()) {
                return;
            }
            let target = match self.finished_queue(&mut state.worked) {
                Ok(t) => t,
                Err(e) => {
                    warn!("falha ao conferir se a fila terminou: {e:#}");
                    None
                }
            };
            let current = state.countdown.as_ref().map(|c| (c.queue_id, c.action));
            if current == target.as_ref().map(|q| (q.id, q.on_finish)) {
                return;
            }
            state.stop_countdown();
            if let Some(q) = target {
                info!(
                    "fila \"{}\" terminou: {:?} em instantes",
                    q.name, q.on_finish
                );
                state.error = None;
                state.countdown = Some(FinishCountdown {
                    queue_id: q.id,
                    queue: q.name,
                    action: q.on_finish,
                    seconds: state.seconds.unwrap_or(FINISH_COUNTDOWN),
                });
                state.timer = CancellationToken::new();
                tokio::spawn(count_down(self.clone(), state.timer.clone()));
            }
            state.info()
        };
        let counting = info.countdown.is_some();
        self.emit_finish(info);
        // O aviso precisa ser visto; a janela que abrir busca a contagem.
        if counting && !crate::server::ui_connected() {
            crate::window::open(&Engine {
                inner: self.clone(),
            });
        }
    }

    /// Inicia downloads de cada fila aberta, na ordem, até o limite dela e
    /// até o limite total (todas as filas). A ordem da lista decide quem
    /// entra primeiro quando o limite total aperta.
    fn start_next(self: &Arc<Self>) {
        if self.shutting_down.load(Ordering::SeqCst) {
            return;
        }
        let (queues, queued) = match (self.store.queues(), self.store.queued()) {
            (Ok(q), Ok(d)) => (q, d),
            (Err(e), _) | (_, Err(e)) => {
                warn!("falha ao ler a fila: {e:#}");
                return;
            }
        };
        if queued.is_empty() {
            return;
        }
        // (limite, aberta) por fila. Lido antes de travar `active`.
        let limits: HashMap<QueueId, (usize, bool)> = queues
            .iter()
            .map(|q| {
                let info = self.queue_info(q);
                (q.id, (q.max_concurrent.max(1) as usize, info.open))
            })
            .collect();
        let max_total = match lock(&self.settings).max_total {
            0 => usize::MAX,
            n => n as usize,
        };
        // Sem os componentes, os vídeos esperam na fila sem prender os outros.
        let video_ready = queued.iter().any(|d| d.2) && self.video_ready();
        let mut started = Vec::new();
        {
            let mut active = lock(&self.active);
            let mut running: HashMap<QueueId, usize> = HashMap::new();
            for a in active.values() {
                *running.entry(a.queue_id).or_default() += 1;
            }
            for (id, queue_id, is_video) in queued {
                if active.len() >= max_total {
                    break;
                }
                if active.contains_key(&id) || (is_video && !video_ready) {
                    continue;
                }
                // Fila inexistente (não deveria acontecer): vale a Principal.
                let queue_id = if limits.contains_key(&queue_id) {
                    queue_id
                } else {
                    MAIN_QUEUE
                };
                let Some(&(limit, open)) = limits.get(&queue_id) else {
                    continue;
                };
                let n = running.entry(queue_id).or_default();
                if !open || *n >= limit {
                    continue;
                }
                if let Err(e) = self.store.set_status(id, DownloadStatus::Downloading, None) {
                    warn!("falha ao iniciar download {id}: {e:#}");
                    continue;
                }
                *n += 1;
                let cancel = CancellationToken::new();
                let live = Arc::new(Live::default());
                let handle = tokio::spawn(run(self.clone(), id, cancel.clone(), live.clone()));
                active.insert(
                    id,
                    Active {
                        queue_id,
                        cancel,
                        live,
                        handle: Some(handle),
                    },
                );
                started.push(id);
            }
        }
        for id in started {
            self.emit_update(id);
        }
    }
}

/// Contagem regressiva até a ação. Conta em passos de um segundo, e não por um
/// horário final: se o PC for suspenso no meio, ela continua de onde estava
/// em vez de disparar assim que ele voltar.
async fn count_down(inner: Arc<Inner>, timer: CancellationToken) {
    let (action, power) = loop {
        tokio::select! {
            _ = inner.stop.cancelled() => return,
            _ = timer.cancelled() => return,
            _ = tokio::time::sleep(Duration::from_secs(1)) => {}
        }
        let mut state = lock(&inner.finish);
        // Cancelada (e talvez trocada por outra) enquanto esperava a trava.
        if timer.is_cancelled() {
            return;
        }
        let Some(c) = state.countdown.as_mut() else {
            return;
        };
        c.seconds = c.seconds.saturating_sub(1);
        let done = (c.seconds == 0).then_some(c.action);
        if done.is_some() {
            state.countdown = None;
            state.worked.clear();
        }
        inner.emit_finish(state.info());
        if let (Some(action), Some(power)) = (done, state.power.clone()) {
            break (action, power);
        }
    };
    info!("ação ao terminar a fila: {action:?}");
    // Suspender só volta quando o PC acorda.
    let result = tokio::task::spawn_blocking(move || power(action)).await;
    if let Err(e) = result.map_err(Into::into).and_then(|r| r) {
        warn!("falha na ação ao terminar a fila ({action:?}): {e:#}");
        let info = {
            let mut state = lock(&inner.finish);
            state.error = Some((action, format!("{e:#}")));
            state.info()
        };
        inner.emit_finish(info);
    }
}

/// Tarefa de um download: executa e registra o resultado final.
async fn run(inner: Arc<Inner>, id: DownloadId, cancel: CancellationToken, live: Arc<Live>) {
    let result = download(&inner, id, &cancel, &live).await;
    live.speed.store(0, Ordering::Relaxed);
    // Com outro antivírus no lugar do Defender, não há o que pedir a ele.
    let wanted = matches!(result, Ok(true)) && lock(&inner.settings).defender_scan;
    let scan = wanted && inner.replacing_defender().await.is_none();
    match result {
        Ok(true) => {
            info!("download {id} concluído");
            if let Err(e) = inner.store.set_status(id, DownloadStatus::Completed, None) {
                warn!("falha ao salvar conclusão de {id}: {e:#}");
            } else {
                if let Ok(row) = inner.row(id) {
                    lock(&inner.finish).worked.insert(row.queue_id);
                    if let Some(plugins) = inner.plugins() {
                        tokio::spawn(async move { plugins.on_finish(&row).await });
                    }
                }
                if scan {
                    match inner.store.set_scan(id, &ScanState::Scanning) {
                        Ok(()) => inner.spawn_scan(id),
                        Err(e) => warn!("falha ao pedir a verificação de {id}: {e:#}"),
                    }
                }
            }
        }
        Ok(false) => debug!("download {id} parado"),
        Err(_) if cancel.is_cancelled() => debug!("download {id} parado"),
        Err(e) => {
            let msg = format!("{e:#}");
            warn!("download {id} falhou: {msg}");
            if let Err(e) = inner
                .store
                .set_status(id, DownloadStatus::Failed, Some(&msg))
            {
                warn!("falha ao salvar erro de {id}: {e:#}");
            }
        }
    }
    lock(&inner.active).remove(&id);
    inner.emit_update(id);
    inner.schedule();
}

/// Executa `fut` a menos que `cancel` dispare antes (`None`).
async fn or_cancel<T>(cancel: &CancellationToken, fut: impl Future<Output = T>) -> Option<T> {
    tokio::select! {
        biased;
        _ = cancel.cancelled() => None,
        v = fut => Some(v),
    }
}

/// Baixa (ou retoma) um download. `Ok(true)` = concluído, `Ok(false)` = parado.
async fn download(
    inner: &Arc<Inner>,
    id: DownloadId,
    cancel: &CancellationToken,
    live: &Arc<Live>,
) -> Result<bool> {
    let mut row = inner.row(id)?;
    let mut dir = create_dir(&row.dir).await?;
    if let Some(quality) = row.video {
        return download_video(inner, &row, quality, cancel, live).await;
    }

    let mut segs = inner.store.segments(id)?;
    let file: File;

    if segs.is_empty() {
        // Primeira execução (ou reinício de um download sem suporte a Range).
        let by_plugins = row.by_rules & BY_PLUGINS != 0;
        let mut given_name = None;
        if by_plugins {
            match or_cancel(cancel, inner.apply_plugins(&mut row)).await {
                Some(name) => given_name = name,
                None => return Ok(false),
            }
        }
        let Some(probe) =
            or_cancel(cancel, http::probe(&inner.client, &row.url, &row.origin())).await
        else {
            return Ok(false);
        };
        let probe = probe?;
        let total = probe.total_size.filter(|&t| t > 0);
        let resumable = probe.ranges && total.is_some();
        let server_name = given_name.or_else(|| probe.file_name.clone());
        if row.by_rules & (BY_RULES_DIR | BY_RULES_QUEUE) != 0 {
            // Agora o nome é o definitivo: as regras decidem a pasta e a fila.
            let name = server_name.as_deref().unwrap_or_default();
            match inner.apply_rules(&row, name)? {
                Some(false) => {}
                // Mudou de fila (espera a vez lá) ou foi pausado agora.
                Some(true) | None => return Ok(false),
            }
            row.dir = inner.row(id)?.dir;
            dir = create_dir(&row.dir).await?;
        }
        {
            // Escolher o nome e gravá-lo no banco sem ninguém no meio.
            let _naming = lock(&inner.naming);
            let file_name = if row.file_name.is_empty() {
                let wanted = server_name.unwrap_or_else(|| "download".into());
                let reserved = inner.store.reserved_names(&row.dir, id)?;
                fileio::unique_path_with(&dir, &wanted, |n| reserved.iter().any(|r| r == n))
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or(wanted)
            } else {
                row.file_name.clone()
            };
            if by_plugins {
                inner.store.save_link(id, &row.url, &row.origin())?;
            }
            inner.store.save_probe(
                id,
                &ProbeUpdate {
                    file_name: &file_name,
                    total_size: probe.total_size,
                    resumable,
                    etag: probe.etag.as_deref(),
                    last_modified: probe.last_modified.as_deref(),
                },
            )?;
        }
        segs = match total {
            Some(t) if resumable => segment::plan(t, row.connections),
            _ => Vec::new(),
        };
        inner.store.replace_segments(id, &segs)?;
        row = inner.row(id)?;
        inner.emit_update(id);
        file = create_part(&part_of(&row), total).await?;
    } else {
        // Retomada: o arquivo parcial precisa existir com o tamanho certo.
        let part = part_of(&row);
        let total = row.total_size.unwrap_or(0);
        let ok = tokio::fs::metadata(&part)
            .await
            .map(|m| m.len() == total)
            .unwrap_or(false);
        if ok {
            file = open_part(&part).await?;
        } else {
            warn!("arquivo parcial de {id} ausente ou com tamanho errado; recomeçando do zero");
            for s in &mut segs {
                s.downloaded = 0;
            }
            inner.store.replace_segments(id, &segs)?;
            file = create_part(&part, row.total_size).await?;
        }
    }

    let resumable = !segs.is_empty();
    let ranges: Vec<Option<(u64, u64)>> = if resumable {
        segs.iter().map(|s| Some((s.start, s.end))).collect()
    } else {
        vec![None]
    };
    let initial: Vec<u64> = if resumable {
        segs.iter().map(|s| s.downloaded).collect()
    } else {
        vec![0]
    };
    live.downloaded
        .store(initial.iter().sum(), Ordering::Relaxed);

    let ctx = Arc::new(SegCtx {
        client: inner.client.clone(),
        url: row.url.clone(),
        origin: row.origin(),
        validator: row.etag.clone().or_else(|| row.last_modified.clone()),
        file: Arc::new(file),
        counters: initial.into_iter().map(AtomicU64::new).collect(),
        live: live.clone(),
        limiter: inner.limiter.clone(),
        cancel: cancel.child_token(),
    });

    let mut set = JoinSet::new();
    for (slot, range) in ranges.iter().enumerate() {
        let done = match range {
            Some((s, e)) => s + ctx.counters[slot].load(Ordering::Relaxed) > *e,
            None => false,
        };
        if !done {
            set.spawn(segment_worker(ctx.clone(), slot, *range));
        }
    }

    let mut ticker = tokio::time::interval(TICK);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    ticker.tick().await;
    let mut last_total = live.downloaded.load(Ordering::Relaxed);
    let mut ticks = 0u32;
    let mut first_err: Option<anyhow::Error> = None;
    loop {
        tokio::select! {
            res = set.join_next() => match res {
                None => break,
                Some(Ok(Ok(()))) => {}
                Some(Ok(Err(e))) => {
                    if first_err.is_none() {
                        first_err = Some(e);
                        ctx.cancel.cancel();
                    }
                }
                Some(Err(join)) => {
                    if first_err.is_none() {
                        first_err = Some(anyhow!(t!("tarefa interna falhou: {join}", join)));
                        ctx.cancel.cancel();
                    }
                }
            },
            _ = ticker.tick() => {
                let total = live.downloaded.load(Ordering::Relaxed);
                let delta = total.saturating_sub(last_total);
                last_total = total;
                let prev = live.speed.load(Ordering::Relaxed);
                let speed = if prev == 0 { delta } else { (prev + delta) / 2 };
                live.speed.store(speed, Ordering::Relaxed);
                ticks += 1;
                if ticks % CHECKPOINT_EVERY == 0 {
                    checkpoint(inner, id, &ctx, &segs).await?;
                }
                inner.emit_update(id);
            }
        }
    }
    checkpoint(inner, id, &ctx, &segs).await?;

    if cancel.is_cancelled() {
        return Ok(false);
    }
    if let Some(e) = first_err {
        return Err(e);
    }
    if resumable {
        let done: u64 = ctx.counters.iter().map(|c| c.load(Ordering::Relaxed)).sum();
        let total = row.total_size.unwrap_or(0);
        if done != total {
            bail!(t!(
                "download incompleto ({done} de {total} bytes)",
                done,
                total
            ));
        }
    }
    drop(ctx); // fecha o arquivo antes de renomear (obrigatório no Windows)

    finalize(inner, &row).await?;
    Ok(true)
}

/// Baixa um vídeo com o yt-dlp e move o arquivo pronto para a pasta de destino.
async fn download_video(
    inner: &Arc<Inner>,
    row: &DownloadRow,
    quality: VideoQuality,
    cancel: &CancellationToken,
    live: &Arc<Live>,
) -> Result<bool> {
    let id = row.id;
    // Absoluta: o yt-dlp roda com a pasta de trabalho como pasta atual.
    let dir = &std::path::absolute(&row.dir)?;
    let found = lock(&inner.tools).tools.find();
    let Some(url) = or_cancel(cancel, photos::canonical_link(&row.url)).await else {
        return Ok(false);
    };
    let job = video::Job {
        tools: found.with_context(|| t!("faltam componentes de vídeo (yt-dlp, ffmpeg ou Deno)"))?,
        url,
        referrer: row.referrer.clone(),
        quality,
        work_dir: video::work_dir(dir, id),
        connections: row.connections,
        speed_limit: lock(&inner.settings).speed_limit,
    };
    live.downloaded.store(row.downloaded, Ordering::Relaxed);
    live.total
        .store(row.total_size.unwrap_or(0), Ordering::Relaxed);
    let mut title = row.file_name.clone();
    let mut updates = 0u32;
    let result = video::run(&job, cancel, |update| {
        let saved = match update {
            video::Update::Info { title: t, size } => {
                if !t.is_empty() {
                    title = t;
                }
                live.total.store(size.unwrap_or(0), Ordering::Relaxed);
                inner.store.save_probe(
                    id,
                    &ProbeUpdate {
                        file_name: &http::sanitize_file_name(&title),
                        total_size: size,
                        resumable: true,
                        etag: None,
                        last_modified: None,
                    },
                )
            }
            video::Update::Progress {
                downloaded,
                total,
                speed,
            } => {
                live.downloaded.store(downloaded, Ordering::Relaxed);
                live.total.store(total.unwrap_or(0), Ordering::Relaxed);
                live.speed.store(speed, Ordering::Relaxed);
                updates += 1;
                if updates % CHECKPOINT_EVERY == 0 {
                    inner.store.save_video_progress(id, total, downloaded)
                } else {
                    Ok(())
                }
            }
        };
        if let Err(e) = saved {
            warn!("falha ao salvar o andamento de {id}: {e:#}");
        }
        inner.emit_update(id);
    })
    .await;
    let result = match result {
        Ok(Some(items)) => fetch_photos(inner, id, &job, items, cancel, live).await,
        Ok(None) => Ok(None),
        Err(e) => Err(e),
    };
    live.speed.store(0, Ordering::Relaxed);
    let total = live.total.load(Ordering::Relaxed);
    let done = live.downloaded.load(Ordering::Relaxed);
    inner
        .store
        .save_video_progress(id, (total > 0).then_some(total), done)?;
    let Ok(Some(files)) = result else {
        // Parado ou com erro: só fica a pasta se houver partes para continuar.
        let (work, tmp) = (job.work_dir.clone(), job.tmp_dir());
        tokio::task::spawn_blocking(move || {
            let _ = tools::remove_dir(&tmp);
            let _ = std::fs::remove_dir(&work); // recusa se não estiver vazia
        })
        .await?;
        return result.map(|_| false);
    };

    let mut size = 0;
    for file in &files {
        size += tokio::fs::metadata(file)
            .await
            .with_context(|| t!("o yt-dlp não deixou o arquivo pronto"))?
            .len();
    }
    if title.is_empty() {
        title = t!("vídeo");
    }
    let target = {
        let _naming = lock(&inner.naming);
        let reserved = inner.store.reserved_names(&row.dir, id)?;
        place(&files, dir, &title, &job.work_dir, |n| {
            reserved.iter().any(|r| r == n)
        })?
    };
    let name = file_name_of(&target);
    inner.store.set_file_name(id, &name)?;
    inner.store.save_video_progress(id, Some(size), size)?;
    live.downloaded.store(size, Ordering::Relaxed);
    live.total.store(size, Ordering::Relaxed);
    inner.store.clear_cookies(id)?;
    let work = job.work_dir;
    tokio::task::spawn_blocking(move || {
        if let Err(e) = tools::remove_dir(&work) {
            warn!("não foi possível apagar {}: {e}", work.display());
        }
    })
    .await?;
    mark_file(row, target).await?;
    Ok(true)
}

/// Baixa as fotos do post. Devolve todos os arquivos, na ordem do post, ou
/// `None` se `cancel` disparou.
async fn fetch_photos(
    inner: &Inner,
    id: DownloadId,
    job: &video::Job,
    items: Vec<video::Item>,
    cancel: &CancellationToken,
    live: &Live,
) -> Result<Option<Vec<PathBuf>>> {
    if items.iter().any(|i| matches!(i, video::Item::Photo(_))) {
        // O tamanho das fotos só se conhece ao baixá-las.
        live.total.store(0, Ordering::Relaxed);
    }
    let mut files = Vec::with_capacity(items.len());
    for (n, item) in items.into_iter().enumerate() {
        let photo = match item {
            video::Item::File(file) => {
                files.push(file);
                continue;
            }
            video::Item::Photo(photo) => photo,
        };
        let stem = job.tmp_dir().join(format!("foto-{n}"));
        let before = live.downloaded.load(Ordering::Relaxed);
        let fetch = photos::fetch(&inner.client, &inner.limiter, &photo, &stem, |n| {
            live.downloaded.fetch_add(n, Ordering::Relaxed);
        });
        let Some(file) = or_cancel(cancel, fetch).await else {
            live.downloaded.store(before, Ordering::Relaxed);
            return Ok(None);
        };
        files.push(file?);
        inner.emit_update(id);
    }
    Ok(Some(files))
}

fn file_name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Põe os arquivos prontos em `dir`: um só vira `título.ext`; vários, uma pasta
/// `título` com `título-1.ext`, `título-2.ext`... Devolve o caminho final.
fn place(
    files: &[PathBuf],
    dir: &Path,
    title: &str,
    work: &Path,
    reserved: impl Fn(&str) -> bool,
) -> Result<PathBuf> {
    let ext = |f: &Path| {
        f.extension()
            .map_or_else(|| "mp4".to_owned(), |e| e.to_string_lossy().into_owned())
    };
    let rename = |from: &Path, to: &Path| {
        std::fs::rename(from, to)
            .with_context(|| t!("não foi possível mover para {path}", path = to.display()))
    };
    if let [file] = files {
        let wanted = http::sanitize_file_name(&format!("{title}.{}", ext(file)));
        let target = fileio::unique_path_with(dir, &wanted, reserved);
        rename(file, &target)?;
        return Ok(target);
    }
    let target = fileio::unique_dir_with(dir, &http::sanitize_file_name(title), reserved);
    let name = file_name_of(&target);
    // Montada na pasta de trabalho, aparece no destino de uma vez.
    let ready = work.join("pronto");
    tools::remove_dir(&ready)?;
    std::fs::create_dir_all(&ready)
        .with_context(|| t!("não foi possível criar {path}", path = ready.display()))?;
    for (n, file) in (1..).zip(files) {
        rename(file, &ready.join(format!("{name}-{n}.{}", ext(file))))?;
    }
    rename(&ready, &target)?;
    Ok(target)
}

/// Apaga a pasta de um post, mas não o que o usuário tenha posto nela.
fn remove_post(dir: &Path) -> std::io::Result<()> {
    let prefix = format!("{}-", file_name_of(dir));
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let ours = entry.file_name().to_string_lossy().starts_with(&prefix);
        if ours && entry.file_type()?.is_file() {
            std::fs::remove_file(entry.path())?;
        }
    }
    if std::fs::read_dir(dir)?.next().is_none() {
        std::fs::remove_dir(dir)?;
    }
    Ok(())
}

/// Arquivos de um download pronto: ele mesmo ou, num post, os da pasta.
fn files_in(path: PathBuf) -> std::io::Result<Vec<PathBuf>> {
    if !path.is_dir() {
        return Ok(vec![path]);
    }
    std::fs::read_dir(path)?.map(|e| Ok(e?.path())).collect()
}

async fn create_dir(dir: &str) -> Result<PathBuf> {
    let dir = PathBuf::from(dir);
    tokio::fs::create_dir_all(&dir).await.with_context(|| {
        t!(
            "não foi possível criar a pasta {path}",
            path = dir.display()
        )
    })?;
    Ok(dir)
}

fn part_of(row: &DownloadRow) -> PathBuf {
    fileio::part_path(&Path::new(&row.dir).join(&row.file_name))
}

/// Cria (ou zera) o arquivo parcial já com o tamanho final.
async fn create_part(path: &Path, size: Option<u64>) -> Result<File> {
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || -> Result<File> {
        let f = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)
            .with_context(|| t!("não foi possível criar {path}", path = path.display()))?;
        if let Some(size) = size {
            f.set_len(size)
                .with_context(|| t!("não foi possível reservar espaço em disco (disco cheio?)"))?;
        }
        Ok(f)
    })
    .await?
}

async fn open_part(path: &Path) -> Result<File> {
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || -> Result<File> {
        File::options()
            .read(true)
            .write(true)
            .open(&path)
            .with_context(|| t!("não foi possível abrir {path}", path = path.display()))
    })
    .await?
}

/// fsync dos dados e, só depois, gravação do progresso no SQLite.
async fn checkpoint(inner: &Inner, id: DownloadId, ctx: &SegCtx, segs: &[Segment]) -> Result<()> {
    let file = ctx.file.clone();
    tokio::task::spawn_blocking(move || file.sync_data())
        .await?
        .with_context(|| t!("falha ao sincronizar o arquivo"))?;
    let total = ctx.live.downloaded.load(Ordering::Relaxed);
    let per: Vec<(u32, u64)> = segs
        .iter()
        .zip(ctx.counters.iter())
        .map(|(s, c)| (s.idx, c.load(Ordering::Relaxed)))
        .collect();
    inner.store.save_progress(id, total, &per)
}

/// Renomeia o `.rusc-part` para o nome final e aplica o Mark-of-the-Web.
async fn finalize(inner: &Inner, row: &DownloadRow) -> Result<()> {
    let dir = Path::new(&row.dir);
    let part = part_of(row);
    let mut target = dir.join(&row.file_name);
    if tokio::fs::try_exists(&target).await.unwrap_or(false) {
        target = fileio::unique_path(dir, &row.file_name);
    }
    tokio::fs::rename(&part, &target).await.with_context(|| {
        t!(
            "não foi possível renomear para {path}",
            path = target.display()
        )
    })?;
    // Cookies só servem enquanto o download não termina.
    inner.store.clear_cookies(row.id)?;
    if let Some(name) = target.file_name().map(|n| n.to_string_lossy().into_owned()) {
        if name != row.file_name {
            inner.store.set_file_name(row.id, &name)?;
        }
    }
    mark_file(row, target).await
}

/// Registra a origem do arquivo pronto. É erro só quando o Windows (ou o
/// antivírus) apagou o arquivo; sem a marca, o download continua válido.
async fn mark_file(row: &DownloadRow, path: PathBuf) -> Result<()> {
    let (url, referrer) = (row.url.clone(), row.referrer.clone());
    tokio::task::spawn_blocking(move || {
        for file in files_in(path)? {
            match mark::apply(&file, &url, referrer.as_deref()) {
                Ok(()) => {}
                Err(mark::Error::Blocked(why)) => bail!("{why}"),
                // Ex.: pendrive FAT32 não tem streams alternativos.
                Err(mark::Error::Io(e)) => {
                    warn!("não foi possível gravar o Mark-of-the-Web: {e}");
                }
            }
        }
        Ok(())
    })
    .await?
}

/// Dados compartilhados pelas conexões de um download.
struct SegCtx {
    client: Client,
    url: String,
    origin: http::Origin,
    /// ETag (ou Last-Modified) para `If-Range`: se o arquivo mudou no
    /// servidor ele responde 200 em vez de 206 e não misturamos versões.
    validator: Option<String>,
    file: Arc<File>,
    /// Bytes já gravados por segmento.
    counters: Vec<AtomicU64>,
    live: Arc<Live>,
    limiter: Arc<RateLimiter>,
    cancel: CancellationToken,
}

enum FetchError {
    Retry(anyhow::Error),
    Fatal(anyhow::Error),
}

/// Baixa um segmento, com novas tentativas e espera exponencial.
async fn segment_worker(ctx: Arc<SegCtx>, slot: usize, range: Option<(u64, u64)>) -> Result<()> {
    let mut attempt = 0u32;
    loop {
        if ctx.cancel.is_cancelled() {
            return Ok(());
        }
        let before = ctx.counters[slot].load(Ordering::Relaxed);
        let (offset, end) = match range {
            Some((s, e)) => {
                let off = s + before;
                if off > e {
                    return Ok(());
                }
                (off, Some(e))
            }
            None => (before, None),
        };
        let err = match fetch(&ctx, slot, offset, end).await {
            Ok(true) => return Ok(()),
            Ok(false) if ctx.cancel.is_cancelled() => return Ok(()),
            Ok(false) => anyhow!(t!("a conexão foi encerrada antes do fim")),
            Err(FetchError::Fatal(e)) => return Err(e),
            Err(FetchError::Retry(e)) => e,
        };
        if range.is_none() {
            // Sem suporte a Range não dá para continuar do meio.
            return Err(err.context(t!("o servidor não permite retomar este download")));
        }
        if ctx.counters[slot].load(Ordering::Relaxed) > before {
            attempt = 0; // houve progresso: zera o contador de falhas
        }
        attempt += 1;
        if attempt > MAX_RETRIES {
            return Err(err.context(t!("falhou após {max} tentativas", max = MAX_RETRIES)));
        }
        let delay = Duration::from_secs(1 << attempt.min(5));
        debug!("segmento {slot}: {err:#}; nova tentativa em {delay:?}");
        if or_cancel(&ctx.cancel, tokio::time::sleep(delay))
            .await
            .is_none()
        {
            return Ok(());
        }
    }
}

/// Uma requisição HTTP. `Ok(true)` = faixa completa; `Ok(false)` = parou antes.
async fn fetch(
    ctx: &SegCtx,
    slot: usize,
    offset: u64,
    end: Option<u64>,
) -> Result<bool, FetchError> {
    let mut req = ctx.client.get(&ctx.url);
    if let Some(e) = end {
        req = req.header(header::RANGE, format!("bytes={offset}-{e}"));
        if let Some(v) = &ctx.validator {
            req = req.header(header::IF_RANGE, v);
        }
    }
    req = ctx.origin.apply(req);
    let resp = match or_cancel(&ctx.cancel, req.send()).await {
        None => return Ok(false),
        Some(r) => r.map_err(|e| FetchError::Retry(e.into()))?,
    };
    let status = resp.status();
    if end.is_some() {
        if status == StatusCode::OK {
            return Err(FetchError::Fatal(anyhow!(t!(
                "o arquivo mudou no servidor (ou o servidor deixou de aceitar retomada); remova e baixe de novo"
            ))));
        }
        if status != StatusCode::PARTIAL_CONTENT {
            let msg = anyhow!(http::describe_status(status));
            return Err(if http::is_fatal_status(status) {
                FetchError::Fatal(msg)
            } else {
                FetchError::Retry(msg)
            });
        }
        let cr = resp
            .headers()
            .get(header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(http::parse_content_range);
        if cr.map(|c| c.start) != Some(offset) {
            return Err(FetchError::Fatal(anyhow!(t!(
                "o servidor devolveu uma faixa diferente da pedida"
            ))));
        }
    } else if !status.is_success() {
        let msg = anyhow!(http::describe_status(status));
        return Err(if http::is_fatal_status(status) {
            FetchError::Fatal(msg)
        } else {
            FetchError::Retry(msg)
        });
    }

    let mut stream = resp.bytes_stream();
    let mut buf: Vec<u8> = Vec::with_capacity(WRITE_BUF);
    let mut pos = offset;
    let mut remaining = end.map(|e| e - offset + 1);
    let outcome = loop {
        let next = tokio::select! {
            biased;
            _ = ctx.cancel.cancelled() => break Ok(false),
            c = stream.next() => c,
        };
        let chunk = match next {
            None => break Ok(remaining.is_none_or(|r| r == 0)),
            Some(Err(e)) => break Err(FetchError::Retry(e.into())),
            Some(Ok(c)) => c,
        };
        let mut data = &chunk[..];
        if let Some(r) = remaining.as_mut() {
            let take = (*r).min(data.len() as u64) as usize;
            data = &data[..take];
            *r -= take as u64;
        }
        if or_cancel(&ctx.cancel, ctx.limiter.acquire(data.len()))
            .await
            .is_none()
        {
            break Ok(false);
        }
        buf.extend_from_slice(data);
        if buf.len() >= WRITE_BUF {
            if let Err(e) = flush(ctx, slot, &mut buf, &mut pos).await {
                break Err(FetchError::Fatal(e));
            }
        }
        if remaining == Some(0) {
            break Ok(true);
        }
    };
    // O que já chegou é válido: grava antes de sair, em qualquer caso.
    flush(ctx, slot, &mut buf, &mut pos)
        .await
        .map_err(FetchError::Fatal)?;
    outcome
}

/// Grava o buffer na posição certa e só então avança os contadores.
async fn flush(ctx: &SegCtx, slot: usize, buf: &mut Vec<u8>, pos: &mut u64) -> Result<()> {
    if buf.is_empty() {
        return Ok(());
    }
    let file = ctx.file.clone();
    let data = std::mem::take(buf);
    let at = *pos;
    let mut data =
        tokio::task::spawn_blocking(move || fileio::write_all_at(&file, &data, at).map(|()| data))
            .await?
            .with_context(|| t!("falha ao gravar no disco"))?;
    let n = data.len() as u64;
    *pos += n;
    ctx.counters[slot].fetch_add(n, Ordering::Relaxed);
    ctx.live.downloaded.fetch_add(n, Ordering::Relaxed);
    data.clear();
    *buf = data; // reaproveita a alocação
    Ok(())
}
