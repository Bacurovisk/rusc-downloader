//! Motor de download: fila, agendamento e transferência multi-conexão.
//!
//! Fluxo de um download:
//! 1. `add` grava o pedido no SQLite com status `queued`.
//! 2. O agendador inicia até `max_concurrent` downloads.
//! 3. Na primeira execução o servidor é sondado; se aceitar `Range`, o
//!    arquivo `.rusc-part` é **pré-alocado** no tamanho final e dividido em
//!    segmentos, cada um baixado por uma conexão que grava direto na sua
//!    posição do arquivo.
//! 4. A cada poucos segundos os dados são sincronizados no disco e só então
//!    o progresso de cada segmento é salvo no banco (checkpoint).
//! 5. Ao terminar, o `.rusc-part` é renomeado (operação instantânea, sem
//!    copiar nem montar partes) e recebe o Mark-of-the-Web.

use anyhow::{Context, Result, anyhow, bail};
use futures_util::StreamExt;
use reqwest::{Client, StatusCode, Url, header};
use rusc_ipc::{
    AddDownload, DownloadId, DownloadInfo, DownloadStatus, Event, Settings, SettingsPatch,
};
use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::sync::broadcast;
use tokio::task::{JoinHandle, JoinSet};
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

use crate::fileio;
use crate::http;
use crate::ratelimit::RateLimiter;
use crate::segment::{self, Segment};
use crate::store::{DownloadRow, NewDownload, ProbeUpdate, Store};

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

/// Handle clonável para o motor.
#[derive(Clone)]
pub struct Engine {
    inner: Arc<Inner>,
}

struct Inner {
    store: Store,
    client: Client,
    limiter: Arc<RateLimiter>,
    settings: Mutex<Settings>,
    active: Mutex<HashMap<DownloadId, Active>>,
    events: broadcast::Sender<Event>,
    shutting_down: AtomicBool,
    /// Serializa a escolha de nomes: dois downloads com o mesmo nome
    /// sugerido não podem pegar o mesmo "arquivo (1).ext".
    naming: Mutex<()>,
}

struct Active {
    cancel: CancellationToken,
    live: Arc<Live>,
    handle: Option<JoinHandle<()>>,
}

/// Contadores ao vivo de um download ativo.
#[derive(Default)]
struct Live {
    downloaded: AtomicU64,
    speed: AtomicU64,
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
        }
    }

    pub fn new(store: Store, client: Client, defaults: Settings) -> Result<Self> {
        let settings = store.load_settings(defaults)?;
        let (events, _) = broadcast::channel(1024);
        Ok(Self {
            inner: Arc::new(Inner {
                limiter: Arc::new(RateLimiter::new(settings.speed_limit)),
                store,
                client,
                settings: Mutex::new(settings),
                active: Mutex::new(HashMap::new()),
                events,
                shutting_down: AtomicBool::new(false),
                naming: Mutex::new(()),
            }),
        })
    }

    /// Recupera downloads interrompidos por queda e começa a fila.
    pub fn start(&self) -> Result<()> {
        let n = self.inner.store.recover_interrupted()?;
        if n > 0 {
            info!("{n} download(s) interrompido(s) voltaram para a fila");
        }
        self.inner.schedule();
        Ok(())
    }

    /// Para tudo salvando o progresso. Os downloads ativos ficam marcados
    /// como `downloading` e serão retomados na próxima inicialização.
    pub async fn shutdown(&self) {
        self.inner.shutting_down.store(true, Ordering::SeqCst);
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
        let dir = req
            .dir
            .filter(|d| !d.trim().is_empty())
            .unwrap_or(settings.download_dir);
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
        let id = self.inner.store.insert(&NewDownload {
            url: url.to_string(),
            referrer: req.referrer.filter(|r| !r.is_empty()),
            cookies: req.cookies.filter(|c| !c.trim().is_empty()),
            user_agent: req.user_agent.filter(|u| !u.trim().is_empty()),
            dir,
            file_name,
            connections,
            status,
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
        self.inner.stop_active(id).await;
        self.inner.store.delete(id)?;
        let _ = self.inner.events.send(Event::DownloadRemoved { id });
        if !row.file_name.is_empty() {
            let final_path = Path::new(&row.dir).join(&row.file_name);
            remove_if_exists(&fileio::part_path(&final_path)).await;
            if delete_file && row.status == DownloadStatus::Completed {
                remove_if_exists(&final_path).await;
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
            bail!("o download já foi concluído");
        }
        let was_running = matches!(
            row.status,
            DownloadStatus::Queued | DownloadStatus::Downloading
        );
        self.inner
            .store
            .set_status(id, DownloadStatus::Paused, None)?;
        self.inner.stop_active(id).await;

        let check = async {
            let probe = http::probe(&self.inner.client, url.as_str(), &row.origin())
                .await
                .context("o novo link não respondeu")?;
            if let Some(old) = row.total_size {
                if probe.total_size != Some(old) {
                    bail!(
                        "o novo link parece ser outro arquivo (tamanho {} em vez de {old} bytes)",
                        probe
                            .total_size
                            .map_or_else(|| "desconhecido".to_owned(), |t| t.to_string())
                    );
                }
            }
            if row.resumable && !probe.ranges {
                bail!("o novo link não permite retomar de onde parou");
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

    pub fn set_settings(&self, patch: SettingsPatch) -> Result<Settings> {
        let new = {
            let mut s = lock(&self.inner.settings);
            if let Some(d) = patch.download_dir.filter(|d| !d.trim().is_empty()) {
                s.download_dir = d;
            }
            if let Some(n) = patch.max_concurrent {
                s.max_concurrent = n.clamp(1, 20);
            }
            if let Some(n) = patch.default_connections {
                s.default_connections = n.clamp(1, MAX_CONNECTIONS);
            }
            if let Some(l) = patch.speed_limit {
                s.speed_limit = l;
            }
            s.clone()
        };
        self.inner.store.save_settings(&new)?;
        self.inner.limiter.set_rate(new.speed_limit);
        let _ = self.inner.events.send(Event::SettingsChanged {
            settings: new.clone(),
        });
        self.inner.schedule();
        Ok(new)
    }
}

fn not_found(id: DownloadId) -> anyhow::Error {
    anyhow!("download {id} não encontrado")
}

fn validate_url(s: &str) -> Result<Url> {
    let url = Url::parse(s.trim()).context("link inválido")?;
    if !matches!(url.scheme(), "http" | "https") {
        bail!("só links http:// e https:// são suportados por enquanto");
    }
    Ok(url)
}

async fn remove_if_exists(p: &Path) {
    match tokio::fs::remove_file(p).await {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => warn!("não foi possível apagar {}: {e}", p.display()),
    }
}

impl Inner {
    fn row(&self, id: DownloadId) -> Result<DownloadRow> {
        self.store.get(id)?.ok_or_else(|| not_found(id))
    }

    fn decorate(&self, row: &DownloadRow) -> DownloadInfo {
        match lock(&self.active).get(&row.id) {
            Some(a) => row.to_info(
                Some(a.live.downloaded.load(Ordering::Relaxed)),
                a.live.speed.load(Ordering::Relaxed),
            ),
            None => row.to_info(None, 0),
        }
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

    /// Inicia downloads da fila até o limite de simultâneos.
    fn schedule(self: &Arc<Self>) {
        if self.shutting_down.load(Ordering::SeqCst) {
            return;
        }
        let max = lock(&self.settings).max_concurrent.max(1) as usize;
        let mut started = Vec::new();
        {
            let mut active = lock(&self.active);
            if active.len() >= max {
                return;
            }
            let queued = match self.store.queued_ids() {
                Ok(q) => q,
                Err(e) => {
                    warn!("falha ao ler a fila: {e:#}");
                    return;
                }
            };
            for id in queued {
                if active.len() >= max {
                    break;
                }
                if active.contains_key(&id) {
                    continue;
                }
                if let Err(e) = self.store.set_status(id, DownloadStatus::Downloading, None) {
                    warn!("falha ao iniciar download {id}: {e:#}");
                    continue;
                }
                let cancel = CancellationToken::new();
                let live = Arc::new(Live::default());
                let handle = tokio::spawn(run(self.clone(), id, cancel.clone(), live.clone()));
                active.insert(
                    id,
                    Active {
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

/// Tarefa de um download: executa e registra o resultado final.
async fn run(inner: Arc<Inner>, id: DownloadId, cancel: CancellationToken, live: Arc<Live>) {
    let result = download(&inner, id, &cancel, &live).await;
    live.speed.store(0, Ordering::Relaxed);
    match result {
        Ok(true) => {
            info!("download {id} concluído");
            if let Err(e) = inner.store.set_status(id, DownloadStatus::Completed, None) {
                warn!("falha ao salvar conclusão de {id}: {e:#}");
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
    let dir = PathBuf::from(&row.dir);
    tokio::fs::create_dir_all(&dir)
        .await
        .with_context(|| format!("não foi possível criar a pasta {}", dir.display()))?;

    let mut segs = inner.store.segments(id)?;
    let file: File;

    if segs.is_empty() {
        // Primeira execução (ou reinício de um download sem suporte a Range).
        let Some(probe) =
            or_cancel(cancel, http::probe(&inner.client, &row.url, &row.origin())).await
        else {
            return Ok(false);
        };
        let probe = probe?;
        let total = probe.total_size.filter(|&t| t > 0);
        let resumable = probe.ranges && total.is_some();
        {
            // Escolher o nome e gravá-lo no banco sem ninguém no meio.
            let _naming = lock(&inner.naming);
            let file_name = if row.file_name.is_empty() {
                let wanted = probe.file_name.clone().unwrap_or_else(|| "download".into());
                let reserved = inner.store.reserved_names(&row.dir, id)?;
                fileio::unique_path_with(&dir, &wanted, |n| reserved.iter().any(|r| r == n))
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or(wanted)
            } else {
                row.file_name.clone()
            };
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
                        first_err = Some(anyhow!("tarefa interna falhou: {join}"));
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
            bail!("download incompleto ({done} de {total} bytes)");
        }
    }
    drop(ctx); // fecha o arquivo antes de renomear (obrigatório no Windows)

    finalize(inner, &row).await?;
    Ok(true)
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
            .with_context(|| format!("não foi possível criar {}", path.display()))?;
        if let Some(size) = size {
            f.set_len(size)
                .context("não foi possível reservar espaço em disco (disco cheio?)")?;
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
            .with_context(|| format!("não foi possível abrir {}", path.display()))
    })
    .await?
}

/// fsync dos dados e, só depois, gravação do progresso no SQLite.
async fn checkpoint(inner: &Inner, id: DownloadId, ctx: &SegCtx, segs: &[Segment]) -> Result<()> {
    let file = ctx.file.clone();
    tokio::task::spawn_blocking(move || file.sync_data())
        .await?
        .context("falha ao sincronizar o arquivo")?;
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
    tokio::fs::rename(&part, &target)
        .await
        .with_context(|| format!("não foi possível renomear para {}", target.display()))?;
    // Cookies só servem enquanto o download não termina.
    inner.store.clear_cookies(row.id)?;
    if let Some(name) = target.file_name().map(|n| n.to_string_lossy().into_owned()) {
        if name != row.file_name {
            inner.store.set_file_name(row.id, &name)?;
        }
    }
    let (url, referrer, path) = (row.url.clone(), row.referrer.clone(), target.clone());
    let motw = tokio::task::spawn_blocking(move || {
        fileio::apply_mark_of_the_web(&path, &url, referrer.as_deref())
    })
    .await?;
    if let Err(e) = motw {
        // Ex.: pendrive FAT32 não tem streams alternativos.
        warn!("não foi possível gravar o Mark-of-the-Web: {e}");
    }
    Ok(())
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
            Ok(false) => anyhow!("a conexão foi encerrada antes do fim"),
            Err(FetchError::Fatal(e)) => return Err(e),
            Err(FetchError::Retry(e)) => e,
        };
        if range.is_none() {
            // Sem suporte a Range não dá para continuar do meio.
            return Err(err.context("o servidor não permite retomar este download"));
        }
        if ctx.counters[slot].load(Ordering::Relaxed) > before {
            attempt = 0; // houve progresso: zera o contador de falhas
        }
        attempt += 1;
        if attempt > MAX_RETRIES {
            return Err(err.context(format!("falhou após {MAX_RETRIES} tentativas")));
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
            return Err(FetchError::Fatal(anyhow!(
                "o arquivo mudou no servidor (ou o servidor deixou de aceitar retomada); remova e baixe de novo"
            )));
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
            return Err(FetchError::Fatal(anyhow!(
                "o servidor devolveu uma faixa diferente da pedida"
            )));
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
            .context("falha ao gravar no disco")?;
    let n = data.len() as u64;
    *pos += n;
    ctx.counters[slot].fetch_add(n, Ordering::Relaxed);
    ctx.live.downloaded.fetch_add(n, Ordering::Relaxed);
    data.clear();
    *buf = data; // reaproveita a alocação
    Ok(())
}
