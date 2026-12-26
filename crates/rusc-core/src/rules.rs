//! Regras automáticas: o tipo do arquivo e o site decidem a subpasta e a fila.
//!
//! Aqui fica só a decisão. Quem a aplica é o motor: ao adicionar, se o nome já
//! é conhecido, ou logo depois da sondagem, antes de criar o arquivo.

use anyhow::{Context, Result, bail};
use reqwest::Url;
use rusc_i18n::t;
use rusc_ipc::{FileKind, QueueId, Rule, VideoQuality};
use std::path::PathBuf;

use crate::http;

const MAX_RULES: usize = 100;
const MAX_EXTENSIONS: usize = 30;
/// Tamanho máximo da subpasta (em caracteres), para sobrar espaço para o nome
/// do arquivo no limite de caminho do Windows.
const MAX_FOLDER: usize = 100;

/// Extensões de cada tipo, em minúsculas. Vazio para `Any` e `Other`.
pub fn extensions(kind: FileKind) -> &'static [&'static str] {
    match kind {
        FileKind::Any | FileKind::Other => &[],
        FileKind::Archive => &[
            "7z", "bz2", "cab", "gz", "rar", "tar", "tbz2", "tgz", "txz", "xz", "zip", "zst",
        ],
        FileKind::Program => &[
            "apk",
            "appimage",
            "appx",
            "appxbundle",
            "deb",
            "dmg",
            "exe",
            "jar",
            "msi",
            "msix",
            "msixbundle",
            "pkg",
            "rpm",
        ],
        FileKind::DiskImage => &["bin", "img", "iso", "vhd", "vhdx"],
        FileKind::Video => &[
            "3gp", "avi", "flv", "m4v", "mkv", "mov", "mp4", "mpeg", "mpg", "ts", "webm", "wmv",
        ],
        FileKind::Audio => &["aac", "flac", "m4a", "mp3", "ogg", "opus", "wav", "wma"],
        FileKind::Document => &[
            "csv", "doc", "docx", "epub", "mobi", "odp", "ods", "odt", "pdf", "ppt", "pptx", "rtf",
            "txt", "xls", "xlsx",
        ],
        FileKind::Image => &[
            "avif", "bmp", "gif", "heic", "jpeg", "jpg", "png", "psd", "svg", "tif", "tiff", "webp",
        ],
    }
}

/// Primeira regra ligada que combina com o download. O site vale para o link e
/// para a página de onde ele veio: muitos sites guardam os arquivos em outro
/// domínio.
pub fn find<'a>(
    rules: &'a [Rule],
    url: &str,
    referrer: Option<&str>,
    file_name: &str,
    video: Option<VideoQuality>,
) -> Option<&'a Rule> {
    let host = |s: &str| Url::parse(s).ok()?.host_str().map(str::to_owned);
    let hosts = [host(url), referrer.and_then(host)];
    let name = file_name.to_lowercase();
    rules.iter().find(|r| {
        r.enabled
            && (r.site.is_empty() || hosts.iter().flatten().any(|h| on_site(h, &r.site)))
            && of_kind(r, &name, video)
    })
}

/// `host` é `site` ou um subdomínio dele?
pub(crate) fn on_site(host: &str, site: &str) -> bool {
    host.strip_suffix(site)
        .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

/// `name` em minúsculas. Num vídeo do yt-dlp o nome só existe no fim, então
/// vale o que foi pedido: vídeo ou só áudio.
fn of_kind(rule: &Rule, name: &str, video: Option<VideoQuality>) -> bool {
    let ends_with = |ext: &str| {
        name.strip_suffix(ext)
            .is_some_and(|rest| rest.ends_with('.'))
    };
    match (rule.kind, video) {
        (FileKind::Any, _) => true,
        (kind, Some(VideoQuality::Audio)) => kind == FileKind::Audio,
        (kind, Some(_)) => kind == FileKind::Video,
        (FileKind::Other, None) => rule.extensions.iter().any(|e| ends_with(e)),
        (kind, None) => extensions(kind).iter().any(|e| ends_with(e)),
    }
}

/// Pasta de destino com a subpasta da regra (já validada, com `/`).
pub fn join(dir: &str, folder: &str) -> String {
    let mut path = PathBuf::from(dir);
    path.extend(folder.split('/').filter(|p| !p.is_empty()));
    path.to_string_lossy().into_owned()
}

/// Confere e arruma as regras que o usuário escreveu.
pub fn validate(rules: Vec<Rule>, queues: &[QueueId]) -> Result<Vec<Rule>> {
    if rules.len() > MAX_RULES {
        bail!(t!("o limite é de {max} regras", max = MAX_RULES));
    }
    rules.into_iter().map(|r| check(r, queues)).collect()
}

fn check(mut r: Rule, queues: &[QueueId]) -> Result<Rule> {
    r.site = clean_site(&r.site)?;
    r.folder = clean_folder(&r.folder)?;
    r.extensions = if r.kind == FileKind::Other {
        clean_extensions(&r.extensions)?
    } else {
        Vec::new()
    };
    if r.queue_id.is_some_and(|q| !queues.contains(&q)) {
        bail!(t!("a fila da regra não existe mais"));
    }
    if r.folder.is_empty() && r.queue_id.is_none() {
        bail!(t!("escolha uma subpasta ou uma fila para a regra"));
    }
    Ok(r)
}

/// Aceita o domínio ou um link inteiro do site: "https://www.exemplo.com/a" → "exemplo.com".
pub(crate) fn clean_site(text: &str) -> Result<String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(String::new());
    }
    let bare = text.strip_prefix("*.").unwrap_or(text);
    let full = if bare.contains("://") {
        bare.to_owned()
    } else {
        format!("https://{bare}")
    };
    let url = Url::parse(&full).ok();
    let host = url
        .as_ref()
        .and_then(Url::host_str)
        .with_context(|| t!("site inválido: \"{text}\" (ex.: exemplo.com)", text))?;
    Ok(host.strip_prefix("www.").unwrap_or(host).to_owned())
}

/// Só uma subpasta: nada de "..", unidade de disco ou nomes que o Windows recusa.
fn clean_folder(text: &str) -> Result<String> {
    let parts: Vec<&str> = text
        .split(['/', '\\'])
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    if let Some(bad) = parts.iter().find(|p| http::sanitize_file_name(p) != **p) {
        bail!(t!(
            "subpasta inválida: \"{bad}\" (use só o nome, ex.: Compactados)",
            bad
        ));
    }
    let folder = parts.join("/");
    if folder.chars().count() > MAX_FOLDER {
        bail!(t!(
            "a subpasta é longa demais (máximo de {max} caracteres)",
            max = MAX_FOLDER
        ));
    }
    Ok(folder)
}

fn clean_extensions(list: &[String]) -> Result<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for text in list {
        let ext = text.trim().trim_start_matches(['*', '.']).to_lowercase();
        if ext.is_empty() || out.contains(&ext) {
            continue;
        }
        if !ext
            .chars()
            .all(|c| c.is_alphanumeric() || "._-+".contains(c))
        {
            bail!(t!(
                "extensão inválida: \"{text}\" (ex.: srt)",
                text = text.trim()
            ));
        }
        out.push(ext);
    }
    if out.is_empty() {
        bail!(t!("escreva as extensões da regra (ex.: srt, torrent)"));
    }
    if out.len() > MAX_EXTENSIONS {
        bail!(t!(
            "o limite é de {max} extensões por regra",
            max = MAX_EXTENSIONS
        ));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(kind: FileKind, site: &str, folder: &str) -> Rule {
        Rule {
            enabled: true,
            kind,
            extensions: Vec::new(),
            site: site.into(),
            folder: folder.into(),
            queue_id: None,
        }
    }

    fn folder(rules: &[Rule], url: &str, referrer: Option<&str>, name: &str) -> String {
        find(rules, url, referrer, name, None).map_or("-".into(), |r| r.folder.clone())
    }

    #[test]
    fn first_match_wins() {
        let mut rules = vec![
            rule(FileKind::Archive, "github.com", "Projetos"),
            rule(FileKind::Archive, "", "Compactados"),
            rule(FileKind::Any, "exemplo.com", "Exemplo"),
        ];
        let gh = "https://github.com/a/b.zip";
        assert_eq!(folder(&rules, gh, None, "b.zip"), "Projetos");
        assert_eq!(
            folder(&rules, "https://x.org/1", None, "B.TAR.GZ"),
            "Compactados"
        );
        assert_eq!(folder(&rules, "https://x.org/1", None, "zip"), "-");
        // Subdomínio conta; outro domínio com o mesmo final, não.
        let at = |u: &str| folder(&rules, u, None, "a.pdf");
        assert_eq!(at("https://cdn.exemplo.com/a.pdf"), "Exemplo");
        assert_eq!(at("https://outroexemplo.com/a.pdf"), "-");
        // Arquivo em outro domínio, clicado numa página do site.
        assert_eq!(
            folder(
                &rules,
                "https://cdn.net/1",
                Some("https://exemplo.com/p"),
                "a.pdf"
            ),
            "Exemplo"
        );
        rules[0].enabled = false;
        assert_eq!(folder(&rules, gh, None, "b.zip"), "Compactados");
    }

    #[test]
    fn videos_match_by_what_was_asked() {
        let rules = [
            rule(FileKind::Audio, "", "Músicas"),
            rule(FileKind::Video, "", "Vídeos"),
        ];
        let url = "https://youtu.be/abc";
        let of = |q| {
            find(&rules, url, None, "", Some(q))
                .unwrap()
                .folder
                .as_str()
        };
        assert_eq!(of(VideoQuality::Audio), "Músicas");
        assert_eq!(of(VideoQuality::P720), "Vídeos");
    }

    #[test]
    fn cleans_what_the_user_typed() {
        let mut r = rule(
            FileKind::Other,
            " https://WWW.Exemplo.com/pagina ",
            " Legendas\\Séries/ ",
        );
        r.extensions = vec![".SRT".into(), "*.ass".into(), "srt".into(), " ".into()];
        let r = check(r, &[1]).unwrap();
        assert_eq!(r.site, "exemplo.com");
        assert_eq!(r.folder, "Legendas/Séries");
        assert_eq!(r.extensions, ["srt", "ass"]);
        assert!(find(&[r], "https://exemplo.com/x", None, "Ep1.srt", None).is_some());
        assert_eq!(clean_site("*.exemplo.com").unwrap(), "exemplo.com");
    }

    #[test]
    fn refuses_unsafe_or_useless_rules() {
        for bad in [
            "..",
            "a/../b",
            "C:\\Windows",
            "a|b",
            "CON",
            "nome.",
            &"a".repeat(101),
        ] {
            assert!(
                check(rule(FileKind::Any, "", bad), &[1]).is_err(),
                "aceitou {bad}"
            );
        }
        assert!(check(rule(FileKind::Any, "não é site", "A"), &[1]).is_err());
        assert!(
            check(rule(FileKind::Any, "", " / "), &[1]).is_err(),
            "não faz nada"
        );
        assert!(
            check(rule(FileKind::Other, "", "A"), &[1]).is_err(),
            "sem extensão"
        );
        let mut r = rule(FileKind::Any, "", "");
        r.queue_id = Some(9);
        assert!(check(r.clone(), &[1]).is_err(), "fila inexistente");
        assert!(check(r, &[1, 9]).is_ok());
    }

    #[test]
    fn every_clipboard_extension_has_a_kind() {
        for ext in crate::clipboard::EXTENSIONS {
            let kinds = FileKind::ALL
                .iter()
                .filter(|k| extensions(**k).contains(ext));
            assert_eq!(kinds.count(), 1, "{ext}");
        }
    }
}
