//! Estado persistente em SQLite (modo WAL).
//!
//! Regra de ouro: o progresso de um segmento só é salvo **depois** que os
//! bytes correspondentes foram gravados (e sincronizados) no arquivo. Se o
//! processo cair, no máximo baixamos de novo alguns segundos de dados.

use anyhow::{Context, Result};
use rusc_ipc::{DownloadId, DownloadInfo, DownloadStatus, Settings};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use crate::segment::Segment;

const SCHEMA_VERSION: i32 = 2;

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
            .with_context(|| format!("não foi possível abrir {}", path.display()))?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // NORMAL + WAL: nunca corrompe; numa queda de energia pode perder só
        // os últimos commits (o que equivale a re-baixar alguns segundos).
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        let version: i32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version < 1 {
            conn.execute_batch(SCHEMA_V1)?;
        }
        if version < 2 {
            conn.execute_batch(SCHEMA_V2)?;
        }
        // Migrações futuras: `if version < 3 { ... }`
        conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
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
                                    connections, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                d.url,
                d.referrer,
                d.cookies,
                d.user_agent,
                d.dir,
                d.file_name,
                d.status.as_str(),
                d.connections,
                now()
            ],
        )?;
        Ok(c.last_insert_rowid())
    }

    const COLUMNS: &'static str =
        "id, url, referrer, dir, file_name, total_size, downloaded, status,
        connections, resumable, etag, last_modified, error, created_at, cookies, user_agent";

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
        let sql = format!("SELECT {} FROM downloads ORDER BY id", Self::COLUMNS);
        let c = self.conn();
        let mut stmt = c.prepare(&sql)?;
        let rows = stmt.query_map([], Self::map_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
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

    /// Ids na fila, em ordem de chegada.
    pub fn queued_ids(&self) -> Result<Vec<DownloadId>> {
        let c = self.conn();
        let mut stmt = c.prepare("SELECT id FROM downloads WHERE status = 'queued' ORDER BY id")?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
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
             etag = ?5, last_modified = ?6 WHERE id = ?1",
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

    pub fn set_file_name(&self, id: DownloadId, file_name: &str) -> Result<()> {
        self.conn().execute(
            "UPDATE downloads SET file_name = ?2 WHERE id = ?1",
            params![id, file_name],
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
        if let Some(v) = get("max_concurrent")?.and_then(|v| v.parse().ok()) {
            s.max_concurrent = v;
        }
        if let Some(v) = get("default_connections")?.and_then(|v| v.parse().ok()) {
            s.default_connections = v;
        }
        if let Some(v) = get("speed_limit")?.and_then(|v| v.parse().ok()) {
            s.speed_limit = v;
        }
        Ok(s)
    }

    pub fn save_settings(&self, s: &Settings) -> Result<()> {
        let mut c = self.conn();
        let tx = c.transaction()?;
        for (k, v) in [
            ("download_dir", s.download_dir.clone()),
            ("max_concurrent", s.max_concurrent.to_string()),
            ("default_connections", s.default_connections.to_string()),
            ("speed_limit", s.speed_limit.to_string()),
        ] {
            tx.execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![k, v],
            )?;
        }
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
        };
        assert_eq!(s.load_settings(d.clone()).unwrap(), d);
        let changed = Settings {
            speed_limit: 1024,
            ..d.clone()
        };
        s.save_settings(&changed).unwrap();
        assert_eq!(s.load_settings(d).unwrap(), changed);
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
