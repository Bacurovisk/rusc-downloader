//! Textos exibidos na lista (tamanhos, velocidade, tempo restante).

use chrono::{DateTime, Datelike, TimeZone};
use rusc_i18n::t;
use rusc_ipc::{DownloadInfo, DownloadStatus, ScanState};
use std::sync::OnceLock;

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
        format!("{} {}", rusc_i18n::decimal(&format!("{v:.1}")), UNITS[u])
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

pub fn status(s: DownloadStatus) -> String {
    match s {
        DownloadStatus::Queued => t!("Na fila"),
        DownloadStatus::Downloading => t!("Baixando"),
        DownloadStatus::Paused => t!("Pausado"),
        DownloadStatus::Completed => t!("Concluído"),
        DownloadStatus::Failed => t!("Falhou"),
    }
}

/// Resultado da verificação com o Defender.
pub fn scan(s: &ScanState) -> String {
    match s {
        ScanState::Scanning => t!("verificando com o Defender..."),
        ScanState::Clean => t!("nenhuma ameaça encontrada (Defender)"),
        ScanState::Threat { name: Some(n) } => format!("AMEAÇA ENCONTRADA: {n}"),
        ScanState::Threat { name: None } => t!("AMEAÇA ENCONTRADA pelo Defender"),
        ScanState::Removed => t!("removido pelo antivírus durante a verificação"),
        ScanState::Failed { reason } => t!("não verificado: {reason}", reason),
    }
}

/// Ordem do dia, mês e ano nas datas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateOrder {
    DayMonthYear,
    MonthDayYear,
    YearMonthDay,
}

impl DateOrder {
    /// Do formato curto do Windows: "dd/MM/yyyy", "M/d/yyyy", "yyyy-MM-dd".
    #[cfg_attr(not(windows), allow(dead_code))]
    fn of_pattern(pattern: &str) -> Self {
        match pattern.chars().find(|c| matches!(c, 'd' | 'M' | 'y')) {
            Some('M') => Self::MonthDayYear,
            Some('y') => Self::YearMonthDay,
            _ => Self::DayMonthYear,
        }
    }

    pub fn join(self, day: &str, month: &str, year: Option<&str>) -> String {
        let parts = match self {
            Self::DayMonthYear => [Some(day), Some(month), year],
            Self::MonthDayYear => [Some(month), Some(day), year],
            Self::YearMonthDay => [year, Some(month), Some(day)],
        };
        parts.into_iter().flatten().collect::<Vec<_>>().join("/")
    }
}

/// A ordem escolhida na região do Windows, que não depende do idioma.
pub fn date_order() -> DateOrder {
    static ORDER: OnceLock<DateOrder> = OnceLock::new();
    *ORDER.get_or_init(system_date_order)
}

#[cfg(windows)]
fn system_date_order() -> DateOrder {
    let pattern = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey("Control Panel\\International")
        .and_then(|key| key.get_value::<String, _>("sShortDate"));
    DateOrder::of_pattern(&pattern.unwrap_or_default())
}

#[cfg(not(windows))]
fn system_date_order() -> DateOrder {
    DateOrder::DayMonthYear
}

/// Quando o download foi adicionado: "21/12 21:05", com o ano se não for o atual.
pub fn date<Tz: TimeZone>(created_at: i64, now: &DateTime<Tz>, order: DateOrder) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let Some(t) = DateTime::from_timestamp(created_at, 0) else {
        return String::new();
    };
    let t = t.with_timezone(&now.timezone());
    let year = (t.year() != now.year()).then_some("%Y");
    let format = format!("{} %H:%M", order.join("%d", "%m", year));
    t.format(&format).to_string()
}

/// Linha de detalhes: "Baixando · 12,0 MB de 100,0 MB · 2,5 MB/s · faltam 35s".
/// `place`: a vez dele na fila, se estiver esperando.
/// `missing`: concluído, mas o arquivo não está mais na pasta.
pub fn detail(d: &DownloadInfo, place: Option<usize>, missing: bool) -> String {
    if d.status == DownloadStatus::Failed {
        return match &d.error {
            Some(reason) => t!("Falhou: {reason}", reason),
            None => status(d.status),
        };
    }
    let mut parts = vec![match place {
        Some(n) => t!("{n}º na fila", n),
        None if missing => t!("Apagado ou movido da pasta"),
        None => status(d.status),
    }];
    parts.push(match d.total_size {
        Some(t) if d.status != DownloadStatus::Completed => {
            t!(
                "{done} de {total}",
                done = bytes(d.downloaded),
                total = bytes(t)
            )
        }
        Some(t) => bytes(t),
        None => bytes(d.downloaded),
    });
    if d.status == DownloadStatus::Downloading && d.speed > 0 {
        parts.push(format!("{}/s", bytes(d.speed)));
        if let Some(t) = d.total_size {
            let left = t.saturating_sub(d.downloaded);
            parts.push(t!("faltam {time}", time = duration(left / d.speed)));
        }
    }
    if d.status != DownloadStatus::Completed && !d.resumable && d.total_size.is_some() {
        parts.push(t!("sem retomada"));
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
        let dmy = DateOrder::of_pattern("dd/MM/yyyy");
        let at = |y, m, d, h| brt.with_ymd_and_hms(y, m, d, h, 5, 0).unwrap().timestamp();
        assert_eq!(date(at(2026, 12, 21, 22), &now, dmy), "21/12 22:05");
        assert_eq!(date(at(2025, 12, 31, 23), &now, dmy), "31/12/2025 23:05");
        let mdy = DateOrder::of_pattern("M/d/yyyy");
        assert_eq!(date(at(2026, 12, 21, 22), &now, mdy), "12/21 22:05");
        let ymd = DateOrder::of_pattern("yyyy-MM-dd");
        assert_eq!(date(at(2025, 12, 31, 23), &now, ymd), "2025/12/31 23:05");
        let threat = ScanState::Threat {
            name: Some("Virus:Win32/X".into()),
        };
        assert_eq!(scan(&threat), "AMEAÇA ENCONTRADA: Virus:Win32/X");
    }
}
