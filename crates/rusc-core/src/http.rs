//! Utilitários HTTP: cliente, sondagem do servidor e nome do arquivo.

use anyhow::{Context, Result, bail};
use percent_encoding::percent_decode_str;
use reqwest::header::{self, HeaderMap, HeaderValue};
use reqwest::{Client, RequestBuilder, StatusCode, Url};
use rusc_i18n::t;
use std::time::Duration;

pub const USER_AGENT: &str = concat!("RuscDownloader/", env!("CARGO_PKG_VERSION"));

/// Cria o cliente HTTP compartilhado.
///
/// Forçamos HTTP/1.1: com HTTP/2 todas as "conexões" de um download seriam
/// multiplexadas em uma única conexão TCP, o que anula o ganho do multi-conexão.
pub fn build_client() -> Result<Client> {
    Client::builder()
        .user_agent(USER_AGENT)
        .http1_only()
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::limited(10))
        .build()
        .with_context(|| t!("falha ao criar o cliente HTTP"))
}

/// Cliente que devolve o redirecionamento em vez de segui-lo.
pub fn build_no_redirect_client() -> Result<Client> {
    Client::builder()
        .user_agent(USER_AGENT)
        .http1_only()
        .timeout(Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .with_context(|| t!("falha ao criar o cliente HTTP"))
}

/// De onde o download veio: cabeçalhos copiados do navegador para que o
/// servidor trate o Rusc como a mesma sessão (links que exigem login,
/// proteção contra "hotlink" etc.).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Origin {
    pub referrer: Option<String>,
    pub cookies: Option<String>,
    pub user_agent: Option<String>,
}

impl Origin {
    /// Acrescenta os cabeçalhos ao pedido. Em redirecionamentos para outro
    /// domínio o reqwest remove `Cookie` sozinho.
    pub fn apply(&self, mut req: RequestBuilder) -> RequestBuilder {
        if let Some(r) = &self.referrer {
            req = req.header(header::REFERER, r);
        }
        if let Some(c) = &self.cookies {
            req = req.header(header::COOKIE, c);
        }
        if let Some(ua) = &self.user_agent {
            req = req.header(header::USER_AGENT, ua);
        }
        req
    }
}

/// O que o servidor informou sobre o arquivo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Probe {
    pub total_size: Option<u64>,
    /// O servidor respondeu `206` a um pedido com `Range`.
    pub ranges: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub file_name: Option<String>,
}

/// Sonda a URL com `GET` + `Range: bytes=0-0` (mais confiável que `HEAD`,
/// que muitos servidores tratam de forma diferente). O corpo não é lido.
pub async fn probe(client: &Client, url: &str, origin: &Origin) -> Result<Probe> {
    let req = origin.apply(client.get(url).header(header::RANGE, "bytes=0-0"));
    let resp = req.send().await.with_context(|| t!("falha ao conectar"))?;
    let status = resp.status();
    if !(status.is_success()) {
        bail!("{}", describe_status(status));
    }
    let headers = resp.headers();
    let (total_size, ranges) = if status == StatusCode::PARTIAL_CONTENT {
        let total = headers
            .get(header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(parse_content_range)
            .and_then(|cr| cr.total);
        (total, total.is_some())
    } else {
        (resp.content_length().filter(|&n| n > 0), false)
    };
    let file_name = headers
        .get(header::CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
        .and_then(filename_from_content_disposition)
        .or_else(|| filename_from_url(resp.url()))
        .map(|n| sanitize_file_name(&n));
    Ok(Probe {
        total_size,
        ranges,
        etag: header_string(headers, header::ETAG).filter(|e| !e.starts_with("W/")),
        last_modified: header_string(headers, header::LAST_MODIFIED),
        file_name,
    })
}

fn header_string(h: &HeaderMap<HeaderValue>, name: header::HeaderName) -> Option<String> {
    h.get(name)?.to_str().ok().map(str::to_owned)
}

/// Mensagem amigável para códigos de erro HTTP.
pub fn describe_status(status: StatusCode) -> String {
    match status.as_u16() {
        401 | 403 => t!(
            "acesso negado pelo servidor ({status}); o link pode ter expirado — use \"Atualizar link\"",
            status
        ),
        404 | 410 => t!(
            "arquivo não encontrado ({status}); o link pode ter expirado — use \"Atualizar link\"",
            status
        ),
        _ => t!("o servidor respondeu {status}", status),
    }
}

/// Erros HTTP que não adianta repetir.
pub fn is_fatal_status(status: StatusCode) -> bool {
    matches!(
        status.as_u16(),
        400 | 401 | 403 | 404 | 405 | 410 | 416 | 451
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContentRange {
    pub start: u64,
    pub end: u64,
    pub total: Option<u64>,
}

/// Interpreta `Content-Range: bytes 0-99/1234` (ou `/*`).
pub fn parse_content_range(v: &str) -> Option<ContentRange> {
    let rest = v.trim().strip_prefix("bytes")?.trim_start();
    let (range, total) = rest.split_once('/')?;
    let (s, e) = range.split_once('-')?;
    let start = s.trim().parse().ok()?;
    let end = e.trim().parse().ok()?;
    let total = match total.trim() {
        "*" => None,
        t => Some(t.parse().ok()?),
    };
    (start <= end).then_some(ContentRange { start, end, total })
}

/// Extrai o nome de `Content-Disposition` (prefere `filename*` RFC 5987).
pub fn filename_from_content_disposition(v: &str) -> Option<String> {
    let mut plain = None;
    for part in v.split(';').map(str::trim) {
        let Some((k, val)) = part.split_once('=') else {
            continue;
        };
        let k = k.trim().to_ascii_lowercase();
        let val = val.trim();
        if k == "filename*" {
            // charset'lang'valor-codificado
            let mut it = val.splitn(3, '\'');
            let charset = it.next()?.to_ascii_lowercase();
            let _lang = it.next()?;
            let encoded = it.next()?;
            let bytes: Vec<u8> = percent_decode_str(encoded).collect();
            let name = if charset == "utf-8" {
                String::from_utf8(bytes).ok()?
            } else {
                bytes.iter().map(|&b| b as char).collect()
            };
            if !name.is_empty() {
                return Some(name);
            }
        } else if k == "filename" {
            let unq = val.trim_matches('"').to_owned();
            if !unq.is_empty() {
                plain = Some(unq);
            }
        }
    }
    plain
}

/// Último segmento do caminho da URL, decodificado.
pub fn filename_from_url(url: &Url) -> Option<String> {
    let last = url.path_segments()?.rev().find(|s| !s.is_empty())?;
    let decoded = percent_decode_str(last).decode_utf8_lossy().into_owned();
    (!decoded.is_empty()).then_some(decoded)
}

/// Torna um nome seguro para o Windows (caracteres proibidos, nomes
/// reservados, pontos/espaços no fim, separadores de pasta).
pub fn sanitize_file_name(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    while s.ends_with(['.', ' ']) {
        s.pop();
    }
    let s = s.trim_start().to_owned();
    if s.is_empty() {
        return "download".to_owned();
    }
    let stem = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit());
    let s = if reserved { format!("_{s}") } else { s };
    // Limite prático de 200 caracteres preservando a extensão.
    if s.chars().count() > 200 {
        let (stem, ext) = match s.rfind('.') {
            Some(i) if s.len() - i <= 16 => (&s[..i], &s[i..]),
            _ => (s.as_str(), ""),
        };
        let stem: String = stem.chars().take(200 - ext.chars().count()).collect();
        return format!("{stem}{ext}");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_range() {
        assert_eq!(
            parse_content_range("bytes 0-0/1234"),
            Some(ContentRange {
                start: 0,
                end: 0,
                total: Some(1234)
            })
        );
        assert_eq!(parse_content_range("bytes 10-20/*").unwrap().total, None);
        assert!(parse_content_range("bytes */1234").is_none());
        assert!(parse_content_range("lixo").is_none());
    }

    #[test]
    fn content_disposition() {
        assert_eq!(
            filename_from_content_disposition(r#"attachment; filename="relatório.pdf""#).as_deref(),
            Some("relatório.pdf")
        );
        assert_eq!(
            filename_from_content_disposition(
                r#"attachment; filename="fallback.pdf"; filename*=UTF-8''relat%C3%B3rio%20final.pdf"#
            )
            .as_deref(),
            Some("relatório final.pdf")
        );
        assert_eq!(filename_from_content_disposition("inline"), None);
    }

    #[test]
    fn url_name() {
        let u = Url::parse("https://ex.com/dir/arquivo%20x.zip?token=1").unwrap();
        assert_eq!(filename_from_url(&u).as_deref(), Some("arquivo x.zip"));
        let u = Url::parse("https://ex.com/").unwrap();
        assert_eq!(filename_from_url(&u), None);
    }

    #[test]
    fn sanitize() {
        assert_eq!(sanitize_file_name("a<b>:c?.txt"), "a_b__c_.txt");
        assert_eq!(sanitize_file_name("..\\..\\win.ini"), ".._.._win.ini");
        assert_eq!(sanitize_file_name("CON.txt"), "_CON.txt");
        assert_eq!(sanitize_file_name("com1"), "_com1");
        assert_eq!(sanitize_file_name("console.txt"), "console.txt");
        assert_eq!(sanitize_file_name("nome. . "), "nome");
        assert_eq!(sanitize_file_name(""), "download");
        let long = format!("{}.zip", "a".repeat(300));
        let s = sanitize_file_name(&long);
        assert_eq!(s.chars().count(), 200);
        assert!(s.ends_with(".zip"));
    }
}
