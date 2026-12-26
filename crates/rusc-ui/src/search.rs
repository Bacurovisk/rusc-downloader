//! Busca na lista: palavras do nome, site, data digitada e mês.
//! A janela já tem todos os downloads, então nada disso passa pelo núcleo.

use crate::format::DateOrder;
use chrono::{DateTime, Datelike, Local, NaiveDate};
use rusc_i18n::{n_, t, tr};
use rusc_ipc::DownloadInfo;

/// Primeira opção do seletor de mês.
pub const ANY_DATE: &str = n_!("Qualquer data");

/// Ano e mês (1 a 12), no horário do PC.
pub type Month = (i32, u32);

#[derive(Debug, PartialEq, Eq)]
pub struct Search {
    /// Já sem acentos nem maiúsculas; todas precisam combinar.
    words: Vec<String>,
    pub month: Option<Month>,
    /// Como ler as datas digitadas.
    order: DateOrder,
}

impl Search {
    pub fn new(text: &str, month: Option<Month>, order: DateOrder) -> Self {
        Self {
            words: text.split_whitespace().map(fold).collect(),
            month,
            order,
        }
    }

    pub fn matches(&self, d: &DownloadInfo) -> bool {
        if self.month.is_some() && month_of(d) != self.month {
            return false;
        }
        if self.words.is_empty() {
            return true;
        }
        // Sem nome ainda, a lista mostra o link.
        let name = fold(if d.file_name.is_empty() {
            &d.url
        } else {
            &d.file_name
        });
        let site = fold(site(&d.url));
        self.words.iter().all(|w| {
            name.contains(w)
                || site.contains(w)
                || (w.contains("://") && fold(&d.url).contains(w))
                || day_of(d).is_some_and(|day| is_date(w, day, self.order))
        })
    }
}

/// Minúsculas e sem acentos: "Relatório" e "relatorio" são iguais.
fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        // Acento separado da letra (nomes vindos do macOS).
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

/// "https://user@site.com:8080/a" → "site.com:8080".
fn site(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    host.rsplit_once('@').map_or(host, |(_, h)| h)
}

fn day_of(d: &DownloadInfo) -> Option<NaiveDate> {
    let t = DateTime::from_timestamp(d.created_at, 0)?;
    Some(t.with_timezone(&Local).date_naive())
}

fn month_of(d: &DownloadInfo) -> Option<Month> {
    day_of(d).map(|t| (t.year(), t.month()))
}

/// Data digitada: "21/10", "21/10/2026", "21/10/26" ou "10/2026" (dia e mês
/// na ordem do Windows).
fn is_date(word: &str, day: NaiveDate, order: DateOrder) -> bool {
    let parts: Option<Vec<u32>> = word.split('/').map(|p| p.parse().ok()).collect();
    let year = |y: u32| i64::from(day.year()) == i64::from(if y < 100 { 2000 + y } else { y });
    match parts.as_deref() {
        Some(&[m, y]) if y > 12 => day.month() == m && year(y),
        Some(&[a, b]) => {
            let (d, m) = match order {
                DateOrder::DayMonthYear => (a, b),
                DateOrder::MonthDayYear | DateOrder::YearMonthDay => (b, a),
            };
            day.day() == d && day.month() == m
        }
        Some(&[a, b, c]) => {
            let (d, m, y) = match order {
                DateOrder::DayMonthYear => (a, b, c),
                DateOrder::MonthDayYear => (b, a, c),
                DateOrder::YearMonthDay => (c, b, a),
            };
            day.day() == d && day.month() == m && year(y)
        }
        _ => false,
    }
}

/// Meses que têm downloads, do mais novo para o mais antigo.
pub fn months(infos: &[DownloadInfo]) -> Vec<Month> {
    let mut list: Vec<Month> = infos.iter().filter_map(month_of).collect();
    list.sort_unstable_by(|a, b| b.cmp(a));
    list.dedup();
    list
}

/// "outubro de 2026".
pub fn month_name((year, month): Month) -> String {
    const NAMES: [&str; 12] = [
        n_!("janeiro"),
        n_!("fevereiro"),
        n_!("março"),
        n_!("abril"),
        n_!("maio"),
        n_!("junho"),
        n_!("julho"),
        n_!("agosto"),
        n_!("setembro"),
        n_!("outubro"),
        n_!("novembro"),
        n_!("dezembro"),
    ];
    let name = tr(NAMES.get(month as usize - 1).copied().unwrap_or_default());
    t!("{month} de {year}", month = name, year)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn download(name: &str, url: &str, (y, m, d): (i32, u32, u32)) -> DownloadInfo {
        let at = Local.with_ymd_and_hms(y, m, d, 12, 0, 0).unwrap();
        serde_json::from_value(serde_json::json!({
            "id": 1, "url": url, "file_name": name, "dir": "", "total_size": null,
            "downloaded": 0, "status": "completed", "speed": 0, "connections": 4,
            "resumable": false, "error": null, "created_at": at.timestamp(),
            "queue_id": 1, "position": 1
        }))
        .unwrap()
    }

    #[test]
    fn words_site_and_link() {
        let d = download(
            "Relatório_Final.PDF",
            "https://eu@www.empresa.com.br/baixar?chave=xyz",
            (2026, 10, 21),
        );
        let found = |t: &str| Search::new(t, None, DateOrder::DayMonthYear).matches(&d);
        for t in [
            "",
            "  ",
            "relatorio",
            "RELATÓRIO",
            "relato\u{301}rio",
            "final relatorio",
            "pdf empresa",
            "https://eu@www.empresa.com.br/baixar?chave=xyz",
        ] {
            assert!(found(t), "{t:?}");
        }
        // Todas as palavras precisam combinar; o resto do link não conta.
        for t in ["relatorio zip", "xyz", "baixar", "https://outro.com"] {
            assert!(!found(t), "{t:?}");
        }
        // Sem nome, vale o link que aparece na lista.
        let unnamed = download("", "https://a.com/baixar", (2026, 10, 21));
        assert!(Search::new("baixar", None, DateOrder::DayMonthYear).matches(&unnamed));
    }

    #[test]
    fn dates() {
        let d = download("a.zip", "https://a.com/a.zip", (2026, 10, 1));
        let found = |t: &str| Search::new(t, None, DateOrder::DayMonthYear).matches(&d);
        for t in [
            "01/10",
            "1/10",
            "1/10/2026",
            "01/10/26",
            "10/2026",
            "10/26",
            "zip 1/10",
        ] {
            assert!(found(t), "{t:?}");
        }
        for t in ["2/10", "10/01", "1/10/2025", "11/2026", "/", "1/", "10"] {
            assert!(!found(t), "{t:?}");
        }
    }

    #[test]
    fn by_month() {
        let list = [
            download("c", "https://a.com", (2026, 12, 1)),
            download("b", "https://a.com", (2026, 10, 31)),
            download("a", "https://a.com", (2026, 10, 1)),
            download("z", "https://a.com", (2025, 12, 31)),
        ];
        let all = months(&list);
        assert_eq!(all, [(2026, 12), (2026, 10), (2025, 12)]);
        assert_eq!(month_name(all[1]), "outubro de 2026");
        let october = Search::new("", Some((2026, 10)), DateOrder::DayMonthYear);
        let names: Vec<_> = list
            .iter()
            .filter(|d| october.matches(d))
            .map(|d| d.file_name.as_str())
            .collect();
        assert_eq!(names, ["b", "a"]);
        assert!(!Search::new("a", Some((2026, 12)), DateOrder::DayMonthYear).matches(&list[2]));
    }
}
