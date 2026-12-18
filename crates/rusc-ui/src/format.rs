//! Textos exibidos na lista (tamanhos, velocidade, tempo restante).

use rusc_ipc::{DownloadInfo, DownloadStatus};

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

/// Linha de detalhes: "Baixando · 12,0 MB de 100,0 MB · 2,5 MB/s · faltam 35s".
pub fn detail(d: &DownloadInfo) -> String {
    if d.status == DownloadStatus::Failed {
        return format!(
            "Falhou: {}",
            d.error.as_deref().unwrap_or("erro desconhecido")
        );
    }
    let mut parts = vec![status(d.status).to_owned()];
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
    }
}
