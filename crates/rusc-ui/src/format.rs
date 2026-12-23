//! Textos exibidos na lista (tamanhos, velocidade, tempo restante).

use chrono::{DateTime, Datelike, TimeZone};
use rusc_ipc::{DownloadInfo, DownloadStatus, ScanState};

pub fn bytes(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut u = 0;
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{n} B")
    } else {
        format!("{v:.1} {}", UNITS[u]).replace('.', ",")
    }
}

pub fn duration(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 {
        format!("{h}h{m:02}min")
    } else if m > 0 {
        format!("{m}min{s:02}s")
    } else {
        format!("{s}s")
    }
}

pub fn status(s: DownloadStatus) -> &'static str {
    match s {
        DownloadStatus::Queued => "Na fila",
        DownloadStatus::Downloading => "Baixando",
        DownloadStatus::Paused => "Pausado",
        DownloadStatus::Completed => "Concluído",
        DownloadStatus::Failed => "Falhou",
    }
}

/// Resultado da verificação com o Defender.
pub fn scan(s: &ScanState) -> String {
    match s {
        ScanState::Scanning => "verificando com o Defender...".to_owned(),
        ScanState::Clean => "nenhuma ameaça encontrada (Defender)".to_owned(),
        ScanState::Threat { name: Some(n) } => format!("AMEAÇA ENCONTRADA: {n}"),
        ScanState::Threat { name: None } => "AMEAÇA ENCONTRADA pelo Defender".to_owned(),
        ScanState::Removed => "removido pelo antivírus durante a verificação".to_owned(),
        ScanState::Failed { reason } => format!("não verificado: {reason}"),
    }
}

/// Quando o download foi adicionado: "21/12 21:05", com o ano se não for o atual.
pub fn date<Tz: TimeZone>(created_at: i64, now: &DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let Some(t) = DateTime::from_timestamp(created_at, 0) else {
        return String::new();
    };
    let t = t.with_timezone(&now.timezone());
    let format = if t.year() == now.year() {
        "%d/%m %H:%M"
    } else {
        "%d/%m/%Y %H:%M"
    };
    t.format(format).to_string()
}

/// Linha de detalhes: "Baixando · 12,0 MB de 100,0 MB · 2,5 MB/s · faltam 35s".
/// `place`: a vez dele na fila, se estiver esperando.
/// `missing`: concluído, mas o arquivo não está mais na pasta.
pub fn detail(d: &DownloadInfo, place: Option<usize>, missing: bool) -> String {
    if d.status == DownloadStatus::Failed {
        return format!(
            "Falhou: {}",
            d.error.as_deref().unwrap_or("erro desconhecido")
        );
    }
    let mut parts = vec![match place {
        Some(n) => format!("{n}º na fila"),
        None if missing => "Apagado ou movido da pasta".to_owned(),
        None => status(d.status).to_owned(),
    }];
    parts.push(match d.total_size {
        Some(t) if d.status != DownloadStatus::Completed => {
            format!("{} de {}", bytes(d.downloaded), bytes(t))
        }
        Some(t) => bytes(t),
        None => bytes(d.downloaded),
    });
    if d.status == DownloadStatus::Downloading && d.speed > 0 {
        parts.push(format!("{}/s", bytes(d.speed)));
        if let Some(t) = d.total_size {
            let left = t.saturating_sub(d.downloaded);
            parts.push(format!("faltam {}", duration(left / d.speed)));
        }
    }
    if d.status != DownloadStatus::Completed && !d.resumable && d.total_size.is_some() {
        parts.push("sem retomada".to_owned());
    }
    if let Some(s) = &d.scan {
        parts.push(scan(s));
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(bytes(512), "512 B");
        assert_eq!(bytes(1536), "1,5 KB");
        assert_eq!(bytes(5 * 1024 * 1024), "5,0 MB");
        assert_eq!(duration(35), "35s");
        assert_eq!(duration(125), "2min05s");
        assert_eq!(duration(3725), "1h02min");
        let brt = chrono::FixedOffset::west_opt(3 * 3600).unwrap();
        let now = brt.with_ymd_and_hms(2026, 12, 21, 23, 0, 0).unwrap();
        let at = |y, m, d, h| brt.with_ymd_and_hms(y, m, d, h, 5, 0).unwrap().timestamp();
        assert_eq!(date(at(2026, 12, 21, 22), &now), "21/12 22:05");
        assert_eq!(date(at(2025, 12, 31, 23), &now), "31/12/2025 23:05");
        let threat = ScanState::Threat {
            name: Some("Virus:Win32/X".into()),
        };
        assert_eq!(scan(&threat), "AMEAÇA ENCONTRADA: Virus:Win32/X");
    }
}
