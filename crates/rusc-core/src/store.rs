//! Estado persistente em SQLite (modo WAL).
//!
//! Regra de ouro: o progresso de um segmento só é salvo **depois** que os
//! bytes correspondentes foram gravados (e sincronizados) no arquivo. Se o
//! processo cair, no máximo baixamos de novo alguns segundos de dados.

use anyhow::{Context, Result};
use rusc_i18n::t;
use rusc_ipc::{
    DownloadId, DownloadInfo, DownloadStatus, FinishAction, MAIN_QUEUE, MoveTo, QueueConfig,
    QueueId, Rule, ScanState, Schedule, Settings, VideoQuality,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use crate::segment::Segment;

const SCHEMA_VERSION: i32 = 7;

const SCHEMA_V1: &str = r#"
CREATE TABLE downloads (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    url           TEXT    NOT NULL,
    referrer      TEXT,
    dir           TEXT    NOT NULL,
    file_name     TEXT    NOT NULL DEFAULT '',
    total_size    INTEGER,
    downloaded    INTEGER NOT NULL DEFAULT 0,
    status        TEXT    NOT NULL,
    connections   INTEGER NOT NULL,
    resumable     INTEGER NOT NULL DEFAULT 0,
    etag          TEXT,
    last_modified TEXT,
    error         TEXT,
    created_at    INTEGER NOT NULL,
    completed_at  INTEGER
);
CREATE TABLE segments (
    download_id INTEGER NOT NULL REFERENCES downloads(id) ON DELETE CASCADE,
    idx         INTEGER NOT NULL,
    start       INTEGER NOT NULL,
    end         INTEGER NOT NULL,
    downloaded  INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (download_id, idx)
);
CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
"#;

/// v2: cabeçalhos copiados do navegador (extensão).
const SCHEMA_V2: &str = r#"
ALTER TABLE downloads ADD COLUMN cookies TEXT;
ALTER TABLE downloads ADD COLUMN user_agent TEXT;
"#;

/// v3: várias filas (com limite e agendamento próprios) e ordem dos downloads.
/// Sem `REFERENCES` em `queue_id`: o SQLite não deixa adicionar coluna com
/// chave estrangeira e valor padrão; quem exclui uma fila move os downloads antes.
const SCHEMA_V3: &str = r#"
CREATE TABLE queues (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    name           TEXT    NOT NULL,
    max_concurrent INTEGER NOT NULL,
    sched_enabled  INTEGER NOT NULL DEFAULT 0,
    sched_start    INTEGER NOT NULL DEFAULT 120,
    sched_stop     INTEGER NOT NULL DEFAULT 360,
    sched_days     INTEGER NOT NULL DEFAULT 127
);
INSERT INTO queues (id, name, max_concurrent)
VALUES (1, 'Principal',
        COALESCE((SELECT CAST(value AS INTEGER) FROM settings WHERE key = 'max_concurrent'), 3));
ALTER TABLE downloads ADD COLUMN queue_id INTEGER NOT NULL DEFAULT 1;
ALTER TABLE downloads ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
UPDATE downloads SET position = id;
CREATE INDEX downloads_queue ON downloads (status, queue_id, position);
"#;

/// v4: vídeos pelo yt-dlp (`NULL` = arquivo comum; senão, a qualidade).
const SCHEMA_V4: &str = "ALTER TABLE downloads ADD COLUMN video TEXT;";

/// v5: verificação com o Defender (`NULL` = não pedida; senão, [`ScanState`] em JSON).
const SCHEMA_V5: &str = "ALTER TABLE downloads ADD COLUMN scan TEXT;";

/// v6: o que fazer com o PC quando a fila termina ([`FinishAction`]).
const SCHEMA_V6: &str = "ALTER TABLE queues ADD COLUMN on_finish TEXT NOT NULL DEFAULT 'nothing';";

/// v7: o que as regras automáticas ainda podem mudar no download ([`BY_RULES_DIR`]
/// e [`BY_RULES_QUEUE`]). As regras em si ficam em `settings`, em JSON.
const SCHEMA_V7: &str = "ALTER TABLE downloads ADD COLUMN by_rules INTEGER NOT NULL DEFAULT 0;";

/// A pasta não foi escolhida no pedido: a regra decide quando o nome for conhecido.
pub const BY_RULES_DIR: u8 = 1;
/// Idem para a fila.
pub const BY_RULES_QUEUE: u8 = 2;
/// O link ainda vai passar pelos plugins (ver [`crate::plugins`]).
pub const BY_PLUGINS: u8 = 4;

/// Traz o banco para [`SCHEMA_VERSION`], tudo ou nada.
///
/// O número salvo pode ser menor que o esquema real: até a 0.3.1, uma versão
/// antiga aberta num banco mais novo gravava o número dela por cima. Por isso,
/// da v6 em diante, cada migração confere antes se o que ela cria já existe.
fn migrate(conn: &mut Connection) -> Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let version: i32 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if version >= SCHEMA_VERSION {
        // Banco de um Rusc mais novo: fica como está, inclusive o número.
        return Ok(());
    }
    if version < 1 {
        tx.execute_batch(SCHEMA_V1)?;
    }
    if version < 2 {
        tx.execute_batch(SCHEMA_V2)?;
    }
    if version < 3 {
        tx.execute_batch(SCHEMA_V3)?;
    }
    if version < 4 {
        tx.execute_batch(SCHEMA_V4)?;
    }
    if version < 5 {
        tx.execute_batch(SCHEMA_V5)?;
    }
    if version < 6 && !tx.column_exists(None, "queues", "on_finish")? {
        tx.execute_batch(SCHEMA_V6)?;
    }
    if version < 7 && !tx.column_exists(None, "downloads", "by_rules")? {
        tx.execute_batch(SCHEMA_V7)?;
    }
    // Migrações futuras: `if version < 8 && !(já existe) { ... }`
    tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    tx.commit()?;
    Ok(())
}

/// Fila como está no banco (o estado "aberta agora" é do motor).
#[derive(Debug, Clone, PartialEq)]
pub struct QueueRow {
    pub id: QueueId,
    pub name: String,
    pub max_concurrent: u32,
    pub schedule: Schedule,
    pub on_finish: FinishAction,
}

/// Linha completa de um download (inclui campos internos).
#[derive(Debug, Clone, PartialEq)]
pub struct DownloadRow {
    pub id: DownloadId,
    pub url: String,
    pub referrer: Option<String>,
    pub cookies: Option<String>,
    pub user_agent: Option<String>,
    pub dir: String,
    pub file_name: String,
    pub total_size: Option<u64>,
    pub downloaded: u64,
    pub status: DownloadStatus,
    pub connections: u32,
    pub resumable: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub error: Option<String>,
    pub created_at: i64,
    pub queue_id: QueueId,
    pub position: i64,
    pub video: Option<VideoQuality>,
    pub scan: Option<ScanState>,
    pub by_rules: u8,
}

impl DownloadRow {
    /// Cabeçalhos de origem para os pedidos HTTP deste download.
    pub fn origin(&self) -> crate::http::Origin {
        crate::http::Origin {
            referrer: self.referrer.clone(),
            cookies: self.cookies.clone(),
            user_agent: self.user_agent.clone(),
        }
    }

    pub fn to_info(&self, live_downloaded: Option<u64>, speed: u64) -> DownloadInfo {
        DownloadInfo {
            id: self.id,
            url: self.url.clone(),
            file_name: self.file_name.clone(),
            dir: self.dir.clone(),
            total_size: self.total_size,
            downloaded: live_downloaded.unwrap_or(self.downloaded),
            status: self.status,
            speed,
            connections: self.connections,
            resumable: self.resumable,
            error: self.error.clone(),
            created_at: self.created_at,
            queue_id: self.queue_id,
            position: self.position,
            video: self.video,
            scan: self.scan.clone(),
        }
    }
}

/// Dados para inserir um download novo.
#[derive(Debug, Clone)]
pub struct NewDownload {
    pub url: String,
    pub referrer: Option<String>,
    pub cookies: Option<String>,
    pub user_agent: Option<String>,
    pub dir: String,
    pub file_name: String,
    pub connections: u32,
    pub status: DownloadStatus,
    pub queue_id: QueueId,
    pub video: Option<VideoQuality>,
    pub by_rules: u8,
}

/// Resultado da sondagem salvo antes de começar a baixar.
#[derive(Debug, Clone)]
pub struct ProbeUpdate<'a> {
    pub file_name: &'a str,
    pub total_size: Option<u64>,
    pub resumable: bool,
    pub etag: Option<&'a str>,
    pub last_modified: Option<&'a str>,
}

pub struct Store {
    conn: Mutex<Connection>,
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)
            .with_context(|| t!("não foi possível abrir {path}", path = path.display()))?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // NORMAL + WAL: nunca corrompe; numa queda de energia pode perder só
        // os últimos commits (o que equivale a re-baixar alguns segundos).
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        migrate(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn insert(&self, d: &NewDownload) -> Result<DownloadId> {
        let c = self.conn();
        c.execute(
            "INSERT INTO downloads (url, referrer, cookies, user_agent, dir, file_name, status,
                                    connections, created_at, queue_id, video, by_rules,
                                    position)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12,
                     (SELECT COALESCE(MAX(position), 0) + 1 FROM downloads))",
            params![
                d.url,
                d.referrer,
                d.cookies,
                d.user_agent,
                d.dir,
                d.file_name,
                d.status.as_str(),
                d.connections,
                now(),
                d.queue_id,
                d.video.map(VideoQuality::as_str),
                d.by_rules
            ],
        )?;
        Ok(c.last_insert_rowid())
    }

    const COLUMNS: &'static str =
        "id, url, referrer, dir, file_name, total_size, downloaded, status,
        connections, resumable, etag, last_modified, error, created_at, cookies, user_agent,
        queue_id, position, video, scan, by_rules";

    fn map_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<DownloadRow> {
        let status: String = r.get(7)?;
        Ok(DownloadRow {
            id: r.get(0)?,
            url: r.get(1)?,
            referrer: r.get(2)?,
            dir: r.get(3)?,
            file_name: r.get(4)?,
            total_size: r.get::<_, Option<i64>>(5)?.map(|v| v as u64),
            downloaded: r.get::<_, i64>(6)? as u64,
            status: DownloadStatus::parse(&status).unwrap_or(DownloadStatus::Failed),
            connections: r.get(8)?,
            resumable: r.get(9)?,
            etag: r.get(10)?,
            last_modified: r.get(11)?,
            error: r.get(12)?,
            created_at: r.get(13)?,
            cookies: r.get(14)?,
            user_agent: r.get(15)?,
            queue_id: r.get(16)?,
            position: r.get(17)?,
            video: r
                .get::<_, Option<String>>(18)?
                .map(|v| VideoQuality::parse(&v).unwrap_or_default()),
            scan: r
                .get::<_, Option<String>>(19)?
                .and_then(|v| serde_json::from_str(&v).ok()),
            by_rules: r.get(20)?,
        })
    }

    pub fn get(&self, id: DownloadId) -> Result<Option<DownloadRow>> {
        let sql = format!("SELECT {} FROM downloads WHERE id = ?1", Self::COLUMNS);
        Ok(self
            .conn()
            .query_row(&sql, [id], Self::map_row)
            .optional()?)
    }

    pub fn list(&self) -> Result<Vec<DownloadRow>> {
        let sql = format!(
            "SELECT {} FROM downloads ORDER BY position, id",
            Self::COLUMNS
        );
        let c = self.conn();
        let mut stmt = c.prepare(&sql)?;
        let rows = stmt.query_map([], Self::map_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Já existe um download (em qualquer estado) com essa URL?
    pub fn has_url(&self, url: &str) -> Result<bool> {
        Ok(self
            .conn()
            .query_row(
                "SELECT 1 FROM downloads WHERE url = ?1 LIMIT 1",
                [url],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// Nomes já reservados na pasta por outros downloads ainda não concluídos
    /// (o `.rusc-part` deles pode nem existir ainda).
    pub fn reserved_names(&self, dir: &str, except: DownloadId) -> Result<Vec<String>> {
        let c = self.conn();
        let mut stmt = c.prepare(
            "SELECT file_name FROM downloads \
             WHERE dir = ?1 AND id <> ?2 AND file_name <> '' AND status <> 'completed'",
        )?;
        let rows = stmt.query_map(params![dir, except], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Downloads aguardando (id, fila, é vídeo), na ordem em que devem começar.
    pub fn queued(&self) -> Result<Vec<(DownloadId, QueueId, bool)>> {
        let c = self.conn();
        let mut stmt = c.prepare(
            "SELECT id, queue_id, video IS NOT NULL FROM downloads
             WHERE status = 'queued' ORDER BY position, id",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Filas com algum download esperando ou baixando.
    pub fn busy_queues(&self) -> Result<Vec<QueueId>> {
        let c = self.conn();
        let mut stmt = c.prepare(
            "SELECT DISTINCT queue_id FROM downloads WHERE status IN ('queued', 'downloading')",
        )?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Há alguma verificação com o Defender pendente?
    pub fn has_scan_running(&self) -> Result<bool> {
        Ok(self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM downloads
             WHERE json_extract(scan, '$.state') = 'scanning')",
            [],
            |r| r.get(0),
        )?)
    }

    /// Ids aguardando, na ordem (atalho para testes e diagnósticos).
    pub fn queued_ids(&self) -> Result<Vec<DownloadId>> {
        Ok(self.queued()?.into_iter().map(|(id, ..)| id).collect())
    }

    fn map_queue(r: &rusqlite::Row<'_>) -> rusqlite::Result<QueueRow> {
        Ok(QueueRow {
            id: r.get(0)?,
            name: r.get(1)?,
            max_concurrent: r.get(2)?,
            schedule: Schedule {
                enabled: r.get(3)?,
                start: r.get(4)?,
                stop: r.get(5)?,
                days: r.get(6)?,
            },
            on_finish: FinishAction::parse(&r.get::<_, String>(7)?).unwrap_or_default(),
        })
    }

    const QUEUE_COLUMNS: &'static str =
        "id, name, max_concurrent, sched_enabled, sched_start, sched_stop, sched_days, on_finish";

    pub fn queues(&self) -> Result<Vec<QueueRow>> {
        let sql = format!("SELECT {} FROM queues ORDER BY id", Self::QUEUE_COLUMNS);
        let c = self.conn();
        let mut stmt = c.prepare(&sql)?;
        let rows = stmt.query_map([], Self::map_queue)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn queue(&self, id: QueueId) -> Result<Option<QueueRow>> {
        let sql = format!("SELECT {} FROM queues WHERE id = ?1", Self::QUEUE_COLUMNS);
        Ok(self
            .conn()
            .query_row(&sql, [id], Self::map_queue)
            .optional()?)
    }

    pub fn insert_queue(&self, q: &QueueConfig) -> Result<QueueId> {
        let c = self.conn();
        c.execute(
            "INSERT INTO queues (name, max_concurrent, sched_enabled, sched_start, sched_stop,
                                 sched_days, on_finish)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                q.name,
                q.max_concurrent,
                q.schedule.enabled,
                q.schedule.start,
                q.schedule.stop,
                q.schedule.days,
                q.on_finish.as_str()
            ],
        )?;
        Ok(c.last_insert_rowid())
    }

    pub fn update_queue(&self, id: QueueId, q: &QueueConfig) -> Result<bool> {
        let n = self.conn().execute(
            "UPDATE queues SET name = ?2, max_concurrent = ?3, sched_enabled = ?4,
             sched_start = ?5, sched_stop = ?6, sched_days = ?7, on_finish = ?8 WHERE id = ?1",
            params![
                id,
                q.name,
                q.max_concurrent,
                q.schedule.enabled,
                q.schedule.start,
                q.schedule.stop,
                q.schedule.days,
                q.on_finish.as_str()
            ],
        )?;
        Ok(n > 0)
    }

    /// Exclui a fila; os downloads dela vão para o fim da Principal.
    /// Devolve os ids movidos. A Principal não pode ser excluída.
    pub fn delete_queue(&self, id: QueueId) -> Result<Vec<DownloadId>> {
        anyhow::ensure!(
            id != MAIN_QUEUE,
            t!("a fila Principal não pode ser excluída")
        );
        let mut c = self.conn();
        let tx = c.transaction()?;
        let moved: Vec<DownloadId> = {
            let mut stmt =
                tx.prepare("SELECT id FROM downloads WHERE queue_id = ?1 ORDER BY position")?;
            let rows = stmt.query_map([id], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for &d in &moved {
            tx.execute(
                "UPDATE downloads SET queue_id = ?2,
                 position = (SELECT MAX(position) + 1 FROM downloads) WHERE id = ?1",
                params![d, MAIN_QUEUE],
            )?;
        }
        tx.execute("DELETE FROM queues WHERE id = ?1", [id])?;
        tx.commit()?;
        Ok(moved)
    }

    /// Move o download para o fim de outra fila, a pedido do usuário: as regras
    /// não mexem mais na fila dele.
    pub fn set_queue(&self, id: DownloadId, queue_id: QueueId) -> Result<()> {
        self.conn().execute(
            "UPDATE downloads SET queue_id = ?2, by_rules = by_rules & ~?3,
             position = (SELECT MAX(position) + 1 FROM downloads) WHERE id = ?1",
            params![id, queue_id, BY_RULES_QUEUE],
        )?;
        Ok(())
    }

    /// Aplica a decisão final das regras a um download que está começando:
    /// grava a pasta e, se a fila for outra, devolve-o para o fim dela.
    /// `None` = ele não está mais baixando (pausado agora) e nada mudou;
    /// senão, diz se mudou de fila.
    pub fn apply_rules(
        &self,
        id: DownloadId,
        dir: &str,
        queue_id: Option<QueueId>,
    ) -> Result<Option<bool>> {
        let mut c = self.conn();
        let tx = c.transaction()?;
        let updated = tx.execute(
            "UPDATE downloads SET dir = ?2 WHERE id = ?1 AND status = 'downloading'",
            params![id, dir],
        )?;
        if updated == 0 {
            return Ok(None);
        }
        let moved = tx.execute(
            "UPDATE downloads SET queue_id = ?2, status = 'queued',
             position = (SELECT MAX(position) + 1 FROM downloads)
             WHERE id = ?1 AND queue_id <> ?2 AND by_rules & ?3 <> 0
             AND EXISTS (SELECT 1 FROM queues WHERE id = ?2)",
            params![id, queue_id, BY_RULES_QUEUE],
        )?;
        // O que é dos plugins continua: se mudou de fila, o link original
        // passa por eles de novo na vez dele.
        tx.execute(
            "UPDATE downloads SET by_rules = by_rules & ?2 WHERE id = ?1",
            params![id, BY_PLUGINS],
        )?;
        tx.commit()?;
        Ok(Some(moved > 0))
    }

    /// Regras automáticas. Uma que esta versão não entende é ignorada.
    pub fn rules(&self) -> Result<Vec<Rule>> {
        let json: Option<String> = self
            .conn()
            .query_row("SELECT value FROM settings WHERE key = 'rules'", [], |r| {
                r.get(0)
            })
            .optional()?;
        let list: Vec<serde_json::Value> = json
            .and_then(|j| serde_json::from_str(&j).ok())
            .unwrap_or_default();
        Ok(list
            .into_iter()
            .filter_map(|v| serde_json::from_value(v).ok())
            .collect())
    }

    pub fn set_rules(&self, rules: &[Rule]) -> Result<()> {
        self.conn().execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES ('rules', ?1)",
            [serde_json::to_string(rules)?],
        )?;
        Ok(())
    }

    /// O que se sabe dos plugins instalados, em JSON (ver [`crate::plugins`]).
    pub fn plugins(&self) -> Result<Option<String>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT value FROM settings WHERE key = 'plugins'",
                [],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn set_plugins(&self, json: &str) -> Result<()> {
        self.conn().execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES ('plugins', ?1)",
            [json],
        )?;
        Ok(())
    }

    /// Reordena o download entre os não concluídos da mesma fila.
    /// Devolve os ids cuja posição mudou.
    pub fn reorder(&self, id: DownloadId, to: MoveTo) -> Result<Vec<DownloadId>> {
        let mut c = self.conn();
        let tx = c.transaction()?;
        let (queue_id, pos): (QueueId, i64) = tx.query_row(
            "SELECT queue_id, position FROM downloads WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let neighbor = |sql: &str| -> rusqlite::Result<Option<(DownloadId, i64)>> {
            tx.query_row(sql, params![queue_id, pos, id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()
        };
        let same = "FROM downloads WHERE queue_id = ?1 AND status <> 'completed' AND id <> ?3";
        let changed = match to {
            MoveTo::Up | MoveTo::Down => {
                // Só troca com quem também espera: trocar com um pausado ou já
                // baixando não mudaria a vez de ninguém.
                let same = "FROM downloads WHERE queue_id = ?1 AND status = 'queued' AND id <> ?3";
                let sql = if to == MoveTo::Up {
                    format!(
                        "SELECT id, position {same} AND position <= ?2 ORDER BY position DESC, id DESC LIMIT 1"
                    )
                } else {
                    format!(
                        "SELECT id, position {same} AND position >= ?2 ORDER BY position, id LIMIT 1"
                    )
                };
                match neighbor(&sql)? {
                    // Posições iguais não deveriam existir, mas trocar não basta nesse caso.
                    Some((other, other_pos)) if other_pos != pos => {
                        tx.execute(
                            "UPDATE downloads SET position = ?2 WHERE id = ?1",
                            params![id, other_pos],
                        )?;
                        tx.execute(
                            "UPDATE downloads SET position = ?2 WHERE id = ?1",
                            params![other, pos],
                        )?;
                        vec![id, other]
                    }
                    _ => Vec::new(),
                }
            }
            MoveTo::Top | MoveTo::Bottom => {
                let sql = if to == MoveTo::Top {
                    format!("SELECT id, position {same} ORDER BY position, id LIMIT 1")
                } else {
                    format!("SELECT id, position {same} ORDER BY position DESC, id DESC LIMIT 1")
                };
                match neighbor(&sql)? {
                    Some((_, edge))
                        if (to == MoveTo::Top && edge <= pos)
                            || (to == MoveTo::Bottom && edge >= pos) =>
                    {
                        let new = if to == MoveTo::Top {
                            edge - 1
                        } else {
                            edge + 1
                        };
                        tx.execute(
                            "UPDATE downloads SET position = ?2 WHERE id = ?1",
                            params![id, new],
                        )?;
                        vec![id]
                    }
                    _ => Vec::new(),
                }
            }
        };
        tx.commit()?;
        Ok(changed)
    }

    pub fn set_status(
        &self,
        id: DownloadId,
        status: DownloadStatus,
        error: Option<&str>,
    ) -> Result<()> {
        let completed_at = (status == DownloadStatus::Completed).then(now);
        self.conn().execute(
            "UPDATE downloads SET status = ?2, error = ?3,
             completed_at = COALESCE(?4, completed_at) WHERE id = ?1",
            params![id, status.as_str(), error, completed_at],
        )?;
        Ok(())
    }

    /// Ao iniciar o núcleo: o que estava "baixando" quando o processo caiu
    /// volta para a fila e será retomado.
    pub fn recover_interrupted(&self) -> Result<usize> {
        Ok(self.conn().execute(
            "UPDATE downloads SET status = 'queued' WHERE status = 'downloading'",
            [],
        )?)
    }

    pub fn save_probe(&self, id: DownloadId, p: &ProbeUpdate<'_>) -> Result<()> {
        self.conn().execute(
            "UPDATE downloads SET file_name = ?2, total_size = ?3, resumable = ?4,
             etag = ?5, last_modified = ?6, by_rules = 0 WHERE id = ?1",
            params![
                id,
                p.file_name,
                p.total_size.map(|v| v as i64),
                p.resumable,
                p.etag,
                p.last_modified
            ],
        )?;
        Ok(())
    }

    /// Esquece os cookies de um download (chamado quando ele termina).
    pub fn clear_cookies(&self, id: DownloadId) -> Result<()> {
        self.conn()
            .execute("UPDATE downloads SET cookies = NULL WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Vídeo: tamanho (estimado até terminar) e bytes já baixados.
    pub fn save_video_progress(&self, id: DownloadId, total: Option<u64>, done: u64) -> Result<()> {
        self.conn().execute(
            "UPDATE downloads SET total_size = ?2, downloaded = ?3 WHERE id = ?1",
            params![id, total.map(|v| v as i64), done as i64],
        )?;
        Ok(())
    }

    /// Esquece as verificações que falharam: o motivo pode não valer mais.
    pub fn clear_failed_scans(&self) -> Result<()> {
        self.conn().execute(
            "UPDATE downloads SET scan = NULL WHERE json_extract(scan, '$.state') = 'failed'",
            [],
        )?;
        Ok(())
    }

    pub fn set_scan(&self, id: DownloadId, scan: &ScanState) -> Result<()> {
        self.conn().execute(
            "UPDATE downloads SET scan = ?2 WHERE id = ?1",
            params![id, serde_json::to_string(scan)?],
        )?;
        Ok(())
    }

    pub fn set_file_name(&self, id: DownloadId, file_name: &str) -> Result<()> {
        self.conn().execute(
            "UPDATE downloads SET file_name = ?2 WHERE id = ?1",
            params![id, file_name],
        )?;
        Ok(())
    }

    /// Grava o link que um plugin deu, com a origem que vale para ele.
    pub fn save_link(&self, id: DownloadId, url: &str, origin: &crate::http::Origin) -> Result<()> {
        self.conn().execute(
            "UPDATE downloads SET url = ?2, referrer = ?3, cookies = ?4 WHERE id = ?1",
            params![id, url, origin.referrer, origin.cookies],
        )?;
        Ok(())
    }

    /// Troca a URL ("Atualizar link") e os validadores do novo servidor.
    pub fn update_url(
        &self,
        id: DownloadId,
        url: &str,
        etag: Option<&str>,
        last_modified: Option<&str>,
    ) -> Result<()> {
        self.conn().execute(
            "UPDATE downloads SET url = ?2, etag = ?3, last_modified = ?4 WHERE id = ?1",
            params![id, url, etag, last_modified],
        )?;
        Ok(())
    }

    /// Substitui o plano de segmentos e zera o progresso.
    pub fn replace_segments(&self, id: DownloadId, segs: &[Segment]) -> Result<()> {
        let mut c = self.conn();
        let tx = c.transaction()?;
        tx.execute("DELETE FROM segments WHERE download_id = ?1", [id])?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO segments (download_id, idx, start, end, downloaded)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for s in segs {
                stmt.execute(params![
                    id,
                    s.idx,
                    s.start as i64,
                    s.end as i64,
                    s.downloaded as i64
                ])?;
            }
        }
        let total: u64 = segs.iter().map(|s| s.downloaded).sum();
        tx.execute(
            "UPDATE downloads SET downloaded = ?2 WHERE id = ?1",
            params![id, total as i64],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn segments(&self, id: DownloadId) -> Result<Vec<Segment>> {
        let c = self.conn();
        let mut stmt = c.prepare(
            "SELECT idx, start, end, downloaded FROM segments
             WHERE download_id = ?1 ORDER BY idx",
        )?;
        let rows = stmt.query_map([id], |r| {
            Ok(Segment {
                idx: r.get(0)?,
                start: r.get::<_, i64>(1)? as u64,
                end: r.get::<_, i64>(2)? as u64,
                downloaded: r.get::<_, i64>(3)? as u64,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Salva o progresso de todos os segmentos numa única transação.
    pub fn save_progress(
        &self,
        id: DownloadId,
        total: u64,
        per_segment: &[(u32, u64)],
    ) -> Result<()> {
        let mut c = self.conn();
        let tx = c.transaction()?;
        {
            let mut stmt = tx.prepare(
                "UPDATE segments SET downloaded = ?3 WHERE download_id = ?1 AND idx = ?2",
            )?;
            for (idx, dl) in per_segment {
                stmt.execute(params![id, idx, *dl as i64])?;
            }
        }
        tx.execute(
            "UPDATE downloads SET downloaded = ?2 WHERE id = ?1",
            params![id, total as i64],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete(&self, id: DownloadId) -> Result<()> {
        self.conn()
            .execute("DELETE FROM downloads WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Chaves das extensões que o usuário deixou mandar downloads pela conexão
    /// local, da mais antiga para a mais nova.
    pub fn local_keys(&self) -> Result<Vec<String>> {
        let saved: Option<String> = self
            .conn()
            .query_row(
                "SELECT value FROM settings WHERE key = 'local_keys'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        Ok(saved
            .iter()
            .flat_map(|s| s.split(','))
            .filter(|k| !k.is_empty())
            .map(str::to_owned)
            .collect())
    }

    pub fn save_local_keys(&self, keys: &[String]) -> Result<()> {
        self.conn().execute(
            "INSERT INTO settings (key, value) VALUES ('local_keys', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [keys.join(",")],
        )?;
        Ok(())
    }

    /// Configurações salvas, completando com `defaults` o que faltar.
    pub fn load_settings(&self, defaults: Settings) -> Result<Settings> {
        let c = self.conn();
        let get = |k: &str| -> Result<Option<String>> {
            Ok(
                c.query_row("SELECT value FROM settings WHERE key = ?1", [k], |r| {
                    r.get(0)
                })
                .optional()?,
            )
        };
        let mut s = defaults;
        if let Some(v) = get("download_dir")? {
            s.download_dir = v;
        }
        // Desde a v3 o limite de simultâneos é o da fila Principal.
        if let Some(v) = c
            .query_row(
                "SELECT max_concurrent FROM queues WHERE id = ?1",
                [MAIN_QUEUE],
                |r| r.get(0),
            )
            .optional()?
        {
            s.max_concurrent = v;
        }
        if let Some(v) = get("default_connections")?.and_then(|v| v.parse().ok()) {
            s.default_connections = v;
        }
        if let Some(v) = get("speed_limit")?.and_then(|v| v.parse().ok()) {
            s.speed_limit = v;
        }
        if let Some(v) = get("max_total")?.and_then(|v| v.parse().ok()) {
            s.max_total = v;
        }
        if let Some(v) = get("clipboard_monitor")? {
            s.clipboard_monitor = v != "0";
        }
        if let Some(v) = get("video_quality")?.and_then(|v| VideoQuality::parse(&v)) {
            s.video_quality = v;
        }
        if let Some(v) = get("defender_scan")? {
            s.defender_scan = v != "0";
        }
        if let Some(v) = get("update_check")? {
            s.update_check = v != "0";
        }
        if let Some(v) = get("browser_capture")? {
            s.browser_capture = v != "0";
        }
        if let Some(v) = get("language")? {
            s.language = v;
        }
        Ok(s)
    }

    pub fn save_settings(&self, s: &Settings) -> Result<()> {
        let mut c = self.conn();
        let tx = c.transaction()?;
        for (k, v) in [
            ("download_dir", s.download_dir.clone()),
            ("default_connections", s.default_connections.to_string()),
            ("speed_limit", s.speed_limit.to_string()),
            ("max_total", s.max_total.to_string()),
            ("video_quality", s.video_quality.as_str().to_owned()),
            (
                "clipboard_monitor",
                u8::from(s.clipboard_monitor).to_string(),
            ),
            ("defender_scan", u8::from(s.defender_scan).to_string()),
            ("update_check", u8::from(s.update_check).to_string()),
            ("browser_capture", u8::from(s.browser_capture).to_string()),
            ("language", s.language.clone()),
        ] {
            tx.execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![k, v],
            )?;
        }
        tx.execute(
            "UPDATE queues SET max_concurrent = ?2 WHERE id = ?1",
            params![MAIN_QUEUE, s.max_concurrent],
        )?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::segment;

    fn new_dl(store: &Store) -> DownloadId {
        store
            .insert(&NewDownload {
                url: "https://ex.com/a.zip".into(),
                referrer: None,
                cookies: Some("sessao=1".into()),
                user_agent: None,
                dir: "C:\\Downloads".into(),
                file_name: String::new(),
                connections: 4,
                status: DownloadStatus::Queued,
                queue_id: MAIN_QUEUE,
                video: None,
                by_rules: 0,
            })
            .unwrap()
    }

    #[test]
    fn insert_get_list() {
        let s = Store::open_in_memory().unwrap();
        let id = new_dl(&s);
        let row = s.get(id).unwrap().unwrap();
        assert_eq!(row.status, DownloadStatus::Queued);
        assert_eq!(row.connections, 4);
        assert_eq!(s.list().unwrap().len(), 1);
        assert_eq!(s.queued_ids().unwrap(), vec![id]);
        assert_eq!(row.origin().cookies.as_deref(), Some("sessao=1"));
        s.clear_cookies(id).unwrap();
        assert_eq!(s.get(id).unwrap().unwrap().cookies, None);
        assert_eq!(row.scan, None);
        let threat = ScanState::Threat { name: None };
        s.set_scan(id, &threat).unwrap();
        assert_eq!(s.get(id).unwrap().unwrap().scan, Some(threat.clone()));
        s.clear_failed_scans().unwrap();
        assert_eq!(s.get(id).unwrap().unwrap().scan, Some(threat));
        let failed = ScanState::Failed {
            reason: "erro".into(),
        };
        s.set_scan(id, &failed).unwrap();
        s.clear_failed_scans().unwrap();
        assert_eq!(s.get(id).unwrap().unwrap().scan, None);
    }

    #[test]
    fn migrates_v1_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v1.db");
        {
            let c = Connection::open(&path).unwrap();
            c.execute_batch(SCHEMA_V1).unwrap();
            c.pragma_update(None, "user_version", 1).unwrap();
            c.execute(
                "INSERT INTO downloads (url, dir, status, connections, created_at)
                 VALUES ('https://ex.com/a', 'C:\\D', 'paused', 4, 0)",
                [],
            )
            .unwrap();
        }
        let s = Store::open(&path).unwrap();
        let rows = s.list().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].cookies, None);
        assert_eq!(rows[0].user_agent, None);
        assert_eq!(rows[0].queue_id, MAIN_QUEUE);
    }

    fn user_version(path: &Path) -> i32 {
        Connection::open(path)
            .unwrap()
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap()
    }

    /// A 0.2.0 aberta num banco v6 regravava o número 5; a versão seguinte
    /// tentava criar `on_finish` de novo e o núcleo não abria mais.
    #[test]
    fn opens_v6_database_marked_as_v5() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rusc.db");
        let id = {
            let s = Store::open(&path).unwrap();
            let mut main = s.queue(MAIN_QUEUE).unwrap().unwrap();
            main.on_finish = FinishAction::Shutdown;
            let config = QueueConfig {
                name: main.name,
                max_concurrent: main.max_concurrent,
                schedule: main.schedule,
                on_finish: main.on_finish,
            };
            assert!(s.update_queue(MAIN_QUEUE, &config).unwrap());
            s.conn().pragma_update(None, "user_version", 5).unwrap();
            new_dl(&s)
        };
        let s = Store::open(&path).unwrap();
        assert!(s.get(id).unwrap().is_some());
        let main = s.queue(MAIN_QUEUE).unwrap().unwrap();
        assert_eq!(main.on_finish, FinishAction::Shutdown);
        drop(s);
        assert_eq!(user_version(&path), SCHEMA_VERSION);
    }

    #[test]
    fn keeps_version_of_newer_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rusc.db");
        let newer = SCHEMA_VERSION + 1;
        {
            let s = Store::open(&path).unwrap();
            s.conn().pragma_update(None, "user_version", newer).unwrap();
        }
        Store::open(&path).unwrap();
        assert_eq!(user_version(&path), newer);
    }

    #[test]
    fn migrates_v2_database_into_main_queue() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v2.db");
        {
            let c = Connection::open(&path).unwrap();
            c.execute_batch(SCHEMA_V1).unwrap();
            c.execute_batch(SCHEMA_V2).unwrap();
            c.pragma_update(None, "user_version", 2).unwrap();
            for url in ["https://ex.com/a", "https://ex.com/b"] {
                c.execute(
                    "INSERT INTO downloads (url, dir, status, connections, created_at)
                     VALUES (?1, 'C:\\D', 'queued', 4, 0)",
                    [url],
                )
                .unwrap();
            }
            c.execute(
                "INSERT INTO settings (key, value) VALUES ('max_concurrent', '5')",
                [],
            )
            .unwrap();
        }
        let s = Store::open(&path).unwrap();
        let qs = s.queues().unwrap();
        assert_eq!(qs.len(), 1);
        assert_eq!(qs[0].name, "Principal");
        assert_eq!(qs[0].max_concurrent, 5, "herda o limite antigo");
        assert!(!qs[0].schedule.enabled);
        assert_eq!(qs[0].on_finish, FinishAction::Nothing);
        let rows = s.list().unwrap();
        assert_eq!(rows.iter().map(|r| r.position).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(
            s.queued().unwrap(),
            vec![(1, MAIN_QUEUE, false), (2, MAIN_QUEUE, false)]
        );
    }

    #[test]
    fn queues_crud_and_reorder() {
        let s = Store::open_in_memory().unwrap();
        let a = new_dl(&s);
        let b = new_dl(&s);
        let c = new_dl(&s);
        assert_eq!(s.queued_ids().unwrap(), vec![a, b, c]);

        assert_eq!(s.reorder(c, MoveTo::Top).unwrap(), vec![c]);
        assert_eq!(s.queued_ids().unwrap(), vec![c, a, b]);
        assert_eq!(s.reorder(a, MoveTo::Down).unwrap(), vec![a, b]);
        assert_eq!(s.queued_ids().unwrap(), vec![c, b, a]);
        assert!(
            s.reorder(a, MoveTo::Down).unwrap().is_empty(),
            "já é o último"
        );
        assert!(
            s.reorder(c, MoveTo::Up).unwrap().is_empty(),
            "já é o primeiro"
        );
        assert_eq!(s.reorder(c, MoveTo::Bottom).unwrap(), vec![c]);
        assert_eq!(s.queued_ids().unwrap(), vec![b, a, c]);

        // Um pausado no meio é pulado.
        s.set_status(a, DownloadStatus::Paused, None).unwrap();
        assert_eq!(s.reorder(c, MoveTo::Up).unwrap(), vec![c, b]);
        assert_eq!(s.queued_ids().unwrap(), vec![c, b]);
        s.set_status(a, DownloadStatus::Queued, None).unwrap();
        assert_eq!(s.reorder(c, MoveTo::Bottom).unwrap(), vec![c]);
        assert_eq!(s.queued_ids().unwrap(), vec![a, b, c]);
        assert_eq!(s.reorder(b, MoveTo::Up).unwrap(), vec![b, a]);

        let cfg = QueueConfig {
            name: "Noite".into(),
            max_concurrent: 2,
            schedule: Schedule {
                enabled: true,
                ..Schedule::default()
            },
            on_finish: FinishAction::Sleep,
        };
        let q = s.insert_queue(&cfg).unwrap();
        assert_eq!(s.queue(q).unwrap().unwrap().schedule, cfg.schedule);
        assert_eq!(s.queue(q).unwrap().unwrap().on_finish, FinishAction::Sleep);
        s.set_queue(b, q).unwrap();
        assert_eq!(s.get(b).unwrap().unwrap().queue_id, q);
        // Reordenar só considera a própria fila.
        assert!(s.reorder(b, MoveTo::Up).unwrap().is_empty());
        assert_eq!(
            s.reorder(a, MoveTo::Up).unwrap().len(),
            0,
            "a é o 1º da Principal"
        );

        let renamed = QueueConfig {
            name: "Madrugada".into(),
            on_finish: FinishAction::Shutdown,
            ..cfg
        };
        assert!(s.update_queue(q, &renamed).unwrap());
        let row = s.queue(q).unwrap().unwrap();
        assert_eq!(row.name, "Madrugada");
        assert_eq!(row.on_finish, FinishAction::Shutdown);

        assert!(s.delete_queue(MAIN_QUEUE).is_err());
        assert_eq!(s.delete_queue(q).unwrap(), vec![b]);
        assert_eq!(s.get(b).unwrap().unwrap().queue_id, MAIN_QUEUE);
        assert_eq!(s.queued_ids().unwrap(), vec![a, c, b], "foi para o fim");
        assert_eq!(s.queues().unwrap().len(), 1);
    }

    #[test]
    fn segments_and_progress() {
        let s = Store::open_in_memory().unwrap();
        let id = new_dl(&s);
        let plan = segment::plan(10 * segment::MIN_SEGMENT_SIZE, 4);
        s.replace_segments(id, &plan).unwrap();
        s.save_progress(id, 300, &[(0, 100), (1, 200)]).unwrap();
        let segs = s.segments(id).unwrap();
        assert_eq!(segs[0].downloaded, 100);
        assert_eq!(segs[1].downloaded, 200);
        assert_eq!(segs[2].downloaded, 0);
        assert_eq!(s.get(id).unwrap().unwrap().downloaded, 300);
        s.delete(id).unwrap();
        assert!(s.segments(id).unwrap().is_empty(), "cascade");
    }

    #[test]
    fn recover_interrupted_requeues() {
        let s = Store::open_in_memory().unwrap();
        let id = new_dl(&s);
        s.set_status(id, DownloadStatus::Downloading, None).unwrap();
        assert_eq!(s.recover_interrupted().unwrap(), 1);
        assert_eq!(s.get(id).unwrap().unwrap().status, DownloadStatus::Queued);
    }

    #[test]
    fn settings_roundtrip() {
        let s = Store::open_in_memory().unwrap();
        let d = Settings {
            download_dir: "x".into(),
            max_concurrent: 3,
            default_connections: 8,
            speed_limit: 0,
            max_total: 0,
            clipboard_monitor: true,
            video_quality: VideoQuality::P1080,
            defender_scan: false,
            update_check: true,
            browser_capture: true,
            language: String::new(),
        };
        assert_eq!(s.load_settings(d.clone()).unwrap(), d);
        let changed = Settings {
            speed_limit: 1024,
            max_total: 4,
            clipboard_monitor: false,
            video_quality: VideoQuality::Audio,
            defender_scan: true,
            update_check: false,
            browser_capture: false,
            language: "en".into(),
            ..d.clone()
        };
        s.save_settings(&changed).unwrap();
        assert_eq!(s.load_settings(d.clone()).unwrap(), changed);
        let fewer = Settings {
            max_concurrent: 1,
            ..changed
        };
        s.save_settings(&fewer).unwrap();
        assert_eq!(s.queue(MAIN_QUEUE).unwrap().unwrap().max_concurrent, 1);
        assert_eq!(s.load_settings(d).unwrap(), fewer);
    }

    #[test]
    fn reopen_file_keeps_state() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let id = {
            let s = Store::open(&path).unwrap();
            new_dl(&s)
        };
        let s = Store::open(&path).unwrap();
        assert!(s.get(id).unwrap().is_some());
    }
}
