//! Vídeos pelo yt-dlp (programa externo).
//!
//! O yt-dlp roda como processo separado só enquanto baixa, então não pesa na
//! RAM do núcleo. Ele trabalha numa pasta só dele, dentro da pasta de destino
//! (`.rusc-video-<id>`): os arquivos parciais ficam ali, uma nova execução
//! continua deles e, no fim, o motor move o arquivo pronto para o lugar.

use anyhow::{Context, Result, anyhow, bail};
use reqwest::Url;
use rusc_ipc::{DownloadId, VideoQuality};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio_util::sync::CancellationToken;
use tracing::debug;

use crate::proc;
use crate::tools::Found;

/// Partes baixadas ao mesmo tempo em vídeos segmentados (HLS/DASH).
const MAX_FRAGMENTS: u32 = 4;

/// Tamanho do autor no nome dos arquivos das redes sociais.
const MAX_AUTHOR_LEN: usize = 40;

/// Código de saída do yt-dlp ao parar por `--max-downloads`: deu certo.
const MAX_DOWNLOADS_REACHED: i32 = 101;

// Marcas das linhas que pedimos ao yt-dlp. Os valores vêm em JSON com escapes
// ASCII, para não depender da página de código do console.
const INFO: &str = "RUSC-INFO ";
const PROGRESS: &str = "RUSC-PROGRESS ";
const FILE: &str = "RUSC-FILE ";

/// Site (sem `www.`, `m.` etc.) e partes do caminho de um link HTTP(S).
fn site_and_path(url: &Url) -> Option<(&str, Vec<&str>)> {
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?;
    let host = ["www.", "m.", "music.", "mobile."]
        .iter()
        .find_map(|p| host.strip_prefix(p))
        .unwrap_or(host);
    let parts = url.path_segments()?.filter(|p| !p.is_empty()).collect();
    Some((host, parts))
}

/// O link é a página de um vídeo num site conhecido? Vale para decidir
/// sozinho; em qualquer outro site suportado o usuário escolhe "Vídeo".
/// Mudou aqui ou em [`is_social_post`], mude `isVideoPage` da extensão.
pub fn is_video_page(url: &Url) -> bool {
    let Some((host, parts)) = site_and_path(url) else {
        return false;
    };
    let has_query = |key: &str| url.query_pairs().any(|(k, v)| k == key && !v.is_empty());
    match (host, parts.as_slice()) {
        ("youtube.com", ["watch"]) => has_query("v"),
        ("youtube.com", ["shorts" | "live", _]) => true,
        ("youtu.be" | "dai.ly" | "fb.watch" | "clips.twitch.tv", [_]) => true,
        ("vm.tiktok.com" | "vt.tiktok.com", [_]) => true,
        ("vimeo.com", [id, ..]) => id.bytes().all(|b| b.is_ascii_digit()),
        ("dailymotion.com", ["video", _]) => true,
        ("twitch.tv", ["videos", _] | [_, "clip", _]) => true,
        ("tiktok.com", [_, "video", _] | ["t", _]) => true,
        ("instagram.com", ["reel" | "reels" | "tv", _] | [_, "reel", _]) => true,
        ("facebook.com", ["reel", _] | [_, "videos", ..] | ["share", "v" | "r", _]) => true,
        ("facebook.com", ["watch" | "video.php"]) => has_query("v"),
        ("x.com" | "twitter.com", [_, "status", _, "video", _]) => true,
        _ => false,
    }
}

/// Post de rede social que pode ter vídeo, só fotos ou só texto. É tratado como
/// vídeo (o arquivo do link seria só a página); sem vídeo, termina com um aviso.
pub fn is_social_post(url: &Url) -> bool {
    let Some((host, parts)) = site_and_path(url) else {
        return false;
    };
    match (host, parts.as_slice()) {
        ("x.com" | "twitter.com", [_, "status", _, ..]) => true,
        ("pin.it", [_]) => true,
        (h, ["pin", _, ..]) => is_pinterest(h),
        _ => is_instagram_post(url),
    }
}

/// Post do Instagram: pode misturar fotos e vídeos.
fn is_instagram_post(url: &Url) -> bool {
    site_and_path(url)
        .is_some_and(|(h, p)| h == "instagram.com" && matches!(p[..], ["p", _] | [_, "p", _]))
}

/// `pinterest.com`, `br.pinterest.com`, `pinterest.pt`, `pinterest.com.mx`...
fn is_pinterest(host: &str) -> bool {
    let tld = match host.split_once("pinterest.") {
        Some((sub, tld)) if sub.is_empty() || sub.ends_with('.') => tld,
        _ => return false,
    };
    let mut labels = tld.split('.');
    labels.clone().count() <= 2 && labels.all(|l| l == "com" || l.len() == 2)
}

/// Texto para exibir enquanto o título não é conhecido: "Vídeo de youtube.com".
pub fn placeholder_name(url: &Url) -> String {
    let host = url.host_str().unwrap_or_default();
    format!("Vídeo de {}", host.strip_prefix("www.").unwrap_or(host))
}

/// Pasta de trabalho de um vídeo.
pub fn work_dir(dir: &Path, id: DownloadId) -> PathBuf {
    dir.join(format!(".rusc-video-{id}"))
}

/// O que baixar e com quê.
#[derive(Debug, Clone)]
pub struct Job {
    pub tools: Found,
    pub url: String,
    pub referrer: Option<String>,
    pub quality: VideoQuality,
    pub work_dir: PathBuf,
    pub connections: u32,
    /// Bytes/s; 0 = sem limite.
    pub speed_limit: u64,
}

/// Novidades durante o download.
#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    /// Vídeo identificado, prestes a baixar.
    Info { title: String, size: Option<u64> },
    Progress {
        downloaded: u64,
        total: Option<u64>,
        speed: u64,
    },
}

#[derive(Deserialize)]
struct InfoLine {
    title: Option<String>,
    filesize: Option<f64>,
    filesize_approx: Option<f64>,
    extractor_key: Option<String>,
    id: Option<String>,
    display_id: Option<String>,
    uploader: Option<String>,
    uploader_id: Option<String>,
    channel: Option<String>,
}

/// Nome do arquivo, sem a extensão. Nas redes sociais o título é a legenda do
/// post (hashtags, contagem de reações...), então vale `rede-autor-id`.
fn file_title(i: InfoLine) -> String {
    // Cada site põe o nome de usuário num campo diferente.
    let (site, author, id) = match i.extractor_key.as_deref() {
        Some("TikTok") => ("tiktok", i.uploader, i.id),
        Some("Instagram") => ("instagram", i.channel, i.id),
        Some("Facebook" | "FacebookReel") => ("facebook", i.uploader, i.id),
        // No X, `id` é o da mídia e `display_id` o do post.
        Some("Twitter") => ("x", i.uploader_id, i.display_id.or(i.id)),
        Some("Pinterest") => ("pinterest", i.uploader, i.id),
        _ => return i.title.unwrap_or_default(),
    };
    let Some(id) = id else {
        return i.title.unwrap_or_default();
    };
    let author = readable_author(&author.unwrap_or_default());
    if author.is_empty() {
        format!("{site}-{id}")
    } else {
        format!("{site}-{author}-{id}")
    }
}

/// Autor só com letras latinas, números, `.`, `_` e `-`, ou vazio. Facebook e
/// Pinterest dão o nome de exibição, que pode ser longo e ter emojis e símbolos
/// que a fonte da janela não desenha.
fn readable_author(name: &str) -> String {
    let keep = |c: &char| {
        c.is_ascii_alphanumeric()
            || matches!(c, '.' | '_' | '-')
            || (c.is_alphabetic() && matches!(c, '\u{C0}'..='\u{24F}' | '\u{1E00}'..='\u{1EFF}'))
    };
    let words: Vec<String> = name
        .split_whitespace()
        .map(|w| w.chars().filter(keep).collect())
        .filter(|w: &String| w.contains(char::is_alphanumeric))
        .collect();
    words.join("_").chars().take(MAX_AUTHOR_LEN).collect()
}

#[derive(Deserialize)]
struct ProgressLine {
    format_id: Option<String>,
    downloaded_bytes: Option<f64>,
    total_bytes: Option<f64>,
    total_bytes_estimate: Option<f64>,
    speed: Option<f64>,
}

fn bytes(v: Option<f64>) -> Option<u64> {
    v.filter(|v| v.is_finite() && *v > 0.0).map(|v| v as u64)
}

/// Soma o andamento dos arquivos de um vídeo (imagem e áudio vêm separados).
#[derive(Default)]
struct Totals {
    /// Tamanho informado antes de começar.
    expected: Option<u64>,
    /// (formato, baixado, tamanho) na ordem em que apareceram.
    files: Vec<(String, u64, Option<u64>)>,
}

impl Totals {
    fn update(&mut self, p: &ProgressLine) -> Update {
        let id = p.format_id.clone().unwrap_or_default();
        let done = bytes(p.downloaded_bytes).unwrap_or(0);
        let size = bytes(p.total_bytes).or(bytes(p.total_bytes_estimate));
        match self.files.iter_mut().find(|f| f.0 == id) {
            Some(f) => (f.1, f.2) = (done, size.or(f.2)),
            None => self.files.push((id, done, size)),
        }
        let downloaded = self.files.iter().map(|f| f.1).sum();
        let known: Option<u64> = self.files.iter().map(|f| f.2).sum();
        let total = known
            .max(self.expected)
            .map(|t: u64| t.max(downloaded))
            .filter(|&t| t > 0);
        Update::Progress {
            downloaded,
            total,
            speed: bytes(p.speed).unwrap_or(0),
        }
    }
}

/// Argumentos do yt-dlp.
fn args(job: &Job) -> Vec<String> {
    let mut a: Vec<String> = [
        // Não depende da configuração pessoal de quem já usa o yt-dlp.
        "--ignore-config",
        "--no-update",
        "--encoding",
        "utf-8",
        "--color",
        "never",
        // Um link baixa um vídeo, mesmo que faça parte de uma lista.
        "--no-playlist",
        // Uma transmissão ao vivo não termina.
        "--match-filters",
        "!is_live",
        "--no-simulate",
        "--newline",
        "--progress",
        "--progress-delta",
        "1",
        "--no-mtime",
        "--output",
        "%(extractor)s-%(id).80B.%(ext)s",
    ]
    .map(str::to_owned)
    .to_vec();
    let mut opt = |name: &str, value: String| a.extend([name.to_owned(), value]);
    // No Instagram o primeiro item pode ser uma foto: vale o primeiro vídeo.
    let mixed = Url::parse(&job.url).is_ok_and(|u| is_instagram_post(&u));
    let first = if mixed {
        "--max-downloads"
    } else {
        "--playlist-items"
    };
    opt(first, "1".to_owned());
    opt(
        "--print",
        format!(
            "before_dl:{INFO}%(.{{title,filesize,filesize_approx,extractor_key,id,display_id,\
             uploader,uploader_id,channel}})j"
        ),
    );
    opt("--print", format!("after_move:{FILE}%(filepath)j"));
    opt(
        "--progress-template",
        format!(
            "download:{PROGRESS}{{\"format_id\": %(info.format_id)j, \
             \"downloaded_bytes\": %(progress.downloaded_bytes|null)s, \
             \"total_bytes\": %(progress.total_bytes|null)s, \
             \"total_bytes_estimate\": %(progress.total_bytes_estimate|null)s, \
             \"speed\": %(progress.speed|null)s}}"
        ),
    );
    opt("--paths", job.work_dir.to_string_lossy().into_owned());
    opt(
        "--ffmpeg-location",
        job.tools.ffmpeg_dir.to_string_lossy().into_owned(),
    );
    opt(
        "--js-runtimes",
        format!("deno:{}", job.tools.deno.to_string_lossy()),
    );
    opt(
        "--concurrent-fragments",
        job.connections.clamp(1, MAX_FRAGMENTS).to_string(),
    );
    if job.speed_limit > 0 {
        opt("--limit-rate", job.speed_limit.to_string());
    }
    if let Some(r) = &job.referrer {
        opt("--referer", r.clone());
    }
    // H.264 + AAC na mesma resolução: tocam em qualquer programa do Windows.
    let sort = |res: &str| format!("res:{res},vcodec:h264,acodec:aac");
    match job.quality {
        VideoQuality::Best => {}
        VideoQuality::P1080 => opt("--format-sort", sort("1080")),
        VideoQuality::P720 => opt("--format-sort", sort("720")),
        VideoQuality::P480 => opt("--format-sort", sort("480")),
        VideoQuality::Audio => {
            opt("--format", "ba/b".to_owned());
            opt("--audio-format", "mp3".to_owned());
            opt("--audio-quality", "0".to_owned());
        }
    }
    if job.quality == VideoQuality::Audio {
        a.push("--extract-audio".to_owned());
    } else {
        a.extend(["--merge-output-format", "mp4/mkv"].map(str::to_owned));
    }
    // Depois de `--`, nada é interpretado como opção.
    a.extend(["--".to_owned(), job.url.clone()]);
    a
}

/// Baixa o vídeo (ou continua de onde parou). Devolve o arquivo pronto, ainda
/// na pasta de trabalho, ou `None` se `cancel` disparou.
pub async fn run(
    job: &Job,
    cancel: &CancellationToken,
    mut on_update: impl FnMut(Update),
) -> Result<Option<PathBuf>> {
    // Um yt-dlp.exe de arquivo único se descompacta em TEMP e não limpa ao ser
    // interrompido: assim a sobra fica na pasta de trabalho, que será apagada.
    let tmp = job.work_dir.join("tmp");
    tokio::fs::create_dir_all(&tmp)
        .await
        .with_context(|| format!("não foi possível criar {}", tmp.display()))?;
    let mut cmd = proc::command(&job.tools.ytdlp);
    cmd.args(args(job))
        .current_dir(&job.work_dir)
        .env("TEMP", &tmp)
        .env("TMP", &tmp);
    let (mut child, tree) = proc::spawn(&mut cmd).context("não foi possível iniciar o yt-dlp")?;
    let stdout = child.stdout.take().context("yt-dlp sem saída")?;
    let stderr = child.stderr.take().context("yt-dlp sem saída de erros")?;
    let errors = tokio::spawn(last_error(stderr));

    let mut lines = BufReader::new(stdout).split(b'\n');
    let mut totals = Totals::default();
    let mut file: Option<PathBuf> = None;
    loop {
        let line = tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                let _ = child.start_kill();
                tree.kill();
                let _ = tokio::time::timeout(Duration::from_secs(5), child.wait()).await;
                return Ok(None);
            }
            l = lines.next_segment() => l.context("falha ao ler a saída do yt-dlp")?,
        };
        let Some(line) = line else { break };
        let line = String::from_utf8_lossy(&line);
        let line = line.trim();
        if let Some(json) = line.strip_prefix(PROGRESS) {
            if let Ok(p) = serde_json::from_str::<ProgressLine>(json) {
                on_update(totals.update(&p));
            }
        } else if let Some(json) = line.strip_prefix(INFO) {
            if let Ok(i) = serde_json::from_str::<InfoLine>(json) {
                totals.expected = bytes(i.filesize).or(bytes(i.filesize_approx));
                on_update(Update::Info {
                    title: file_title(i),
                    size: totals.expected,
                });
            }
        } else if let Some(json) = line.strip_prefix(FILE) {
            file = serde_json::from_str::<String>(json).ok().map(PathBuf::from);
        } else if !line.is_empty() {
            debug!("yt-dlp: {line}");
        }
    }
    let status = child.wait().await.context("falha ao esperar o yt-dlp")?;
    let error = errors.await.unwrap_or_default();
    if !status.success() && status.code() != Some(MAX_DOWNLOADS_REACHED) {
        bail!(
            "{}",
            error.map_or_else(
                || format!("o yt-dlp terminou com erro ({status})"),
                |e| describe_error(&e)
            )
        );
    }
    let file = file.ok_or_else(|| {
        anyhow!("nenhum vídeo para baixar neste link (transmissões ao vivo não são suportadas)")
    })?;
    // Só aceitamos um arquivo de dentro da nossa pasta.
    if !file.starts_with(&job.work_dir) {
        bail!("o yt-dlp gravou fora da pasta esperada: {}", file.display());
    }
    Ok(Some(file))
}

/// Lê os erros até o fim e guarda só a última linha `ERROR:`.
async fn last_error(stderr: impl AsyncRead + Unpin) -> Option<String> {
    let mut lines = BufReader::new(stderr).split(b'\n');
    let mut last = None;
    while let Ok(Some(line)) = lines.next_segment().await {
        let line = String::from_utf8_lossy(&line);
        let line = line.trim();
        debug!("yt-dlp: {line}");
        if let Some(e) = line.strip_prefix("ERROR:") {
            last = Some(e.trim().to_owned());
        }
    }
    last
}

/// Mensagem curta em português para os erros mais comuns.
fn describe_error(e: &str) -> String {
    let has = |s: &str| e.contains(s);
    if has("Unsupported URL") {
        return "o yt-dlp não encontrou vídeo neste link".to_owned();
    }
    if has("No video could be found in this tweet")
        || has("There is no video in this post")
        || has("No video formats found")
    {
        return "nenhum vídeo encontrado neste link (fotos ainda não são baixadas); se houver \
                vídeo, clique em \"Procurar atualizações\""
            .to_owned();
    }
    if has("rate-limit") {
        return "o site limitou os acessos sem login; tente de novo mais tarde".to_owned();
    }
    // O yt-dlp sugere `--cookies` sempre que o login resolveria.
    if has("Sign in to confirm")
        || has("login required")
        || has("Private video")
        || has("--cookies")
    {
        return "o site exige login para este vídeo".to_owned();
    }
    if has("Video unavailable") {
        return "o vídeo não está disponível".to_owned();
    }
    let e = e.split("; please report this issue").next().unwrap_or(e);
    let short: String = e.chars().take(300).collect();
    format!("{short} (se persistir, clique em \"Procurar atualizações\")")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(s: &str) -> bool {
        is_video_page(&Url::parse(s).unwrap())
    }

    #[test]
    fn recognizes_video_pages() {
        for u in [
            "https://www.youtube.com/watch?v=abc",
            "https://m.youtube.com/watch?list=PL1&v=abc",
            "https://music.youtube.com/watch?v=abc",
            "https://youtube.com/shorts/abc?feature=share",
            "https://youtu.be/abc?t=10",
            "https://vimeo.com/76979871",
            "https://www.dailymotion.com/video/x8",
            "https://www.twitch.tv/videos/123",
            "https://www.tiktok.com/@alguem/video/123",
            "https://www.instagram.com/reel/abc/",
            "https://www.facebook.com/watch/?v=123",
            "https://www.facebook.com/video.php?v=123",
            "https://www.facebook.com/share/v/abc/",
            "https://www.facebook.com/share/r/abc/",
            "https://www.instagram.com/reels/abc/",
            "https://www.instagram.com/alguem/reel/abc/",
            "https://vt.tiktok.com/abc/",
            "https://www.tiktok.com/t/abc/",
            "https://x.com/alguem/status/123/video/1",
        ] {
            assert!(page(u), "{u}");
        }
        for u in [
            "https://www.youtube.com/",
            "https://www.youtube.com/watch",
            "https://www.youtube.com/playlist?list=PL1",
            "https://www.youtube.com/@canal",
            "https://youtu.be/",
            "https://vimeo.com/features",
            "https://vimeo.com/",
            "https://exemplo.com/watch?v=abc",
            "https://notyoutube.com/watch?v=abc",
            "ftp://youtu.be/abc",
            "https://www.facebook.com/share/p/abc/",
            "https://www.instagram.com/reels/audio/123/",
            "https://www.tiktok.com/@alguem/photo/123",
            "https://x.com/alguem",
        ] {
            assert!(!page(u), "{u}");
        }
    }

    #[test]
    fn recognizes_social_posts() {
        let post = |s: &str| is_social_post(&Url::parse(s).unwrap());
        for u in [
            "https://x.com/alguem/status/123?s=20",
            "https://twitter.com/alguem/status/123/photo/1",
            "https://mobile.twitter.com/alguem/status/123",
            "https://www.instagram.com/p/abc/?img_index=2",
            "https://www.instagram.com/alguem/p/abc/",
            "https://br.pinterest.com/pin/123/",
            "https://www.pinterest.com/pin/titulo--123/",
            "https://pinterest.com.mx/pin/123/",
            "https://pin.it/abc",
        ] {
            assert!(post(u) && !page(u), "{u}");
        }
        for u in [
            "https://x.com/alguem",
            "https://www.instagram.com/alguem/",
            "https://br.pinterest.com/alguem/pasta/",
            "https://pinterest.exemplo.com/pin/123/",
            "https://notpinterest.com/pin/123/",
            "https://ex.com/pin/123",
        ] {
            assert!(!post(u), "{u}");
        }
    }

    fn job(quality: VideoQuality) -> Job {
        Job {
            tools: Found {
                ytdlp: "yt-dlp".into(),
                ffmpeg_dir: "ff".into(),
                deno: "deno".into(),
            },
            url: "https://ex.com/-v".into(),
            referrer: None,
            quality,
            work_dir: "w".into(),
            connections: 8,
            speed_limit: 1000,
        }
    }

    #[test]
    fn builds_arguments() {
        let a = args(&job(VideoQuality::P720)).join(" ");
        assert!(a.ends_with("-- https://ex.com/-v"), "{a}");
        assert!(a.contains("--format-sort res:720,"));
        assert!(a.contains("--limit-rate 1000 "));
        assert!(a.contains("--concurrent-fragments 4 "));
        assert!(!a.contains("--extract-audio"));
        let a = args(&job(VideoQuality::Audio)).join(" ");
        assert!(a.contains("--audio-format mp3") && a.contains("--extract-audio"));
        assert!(!a.contains("--merge-output-format"));
        assert!(!args(&job(VideoQuality::Best)).contains(&"--format-sort".to_owned()));
        assert!(a.contains("--playlist-items 1") && !a.contains("--max-downloads"));
        let mut post = job(VideoQuality::Best);
        post.url = "https://www.instagram.com/p/abc/".into();
        let a = args(&post).join(" ");
        assert!(a.contains("--max-downloads 1") && !a.contains("--playlist-items"));
    }

    #[test]
    fn sums_separate_streams() {
        let line = |id: &str, done: f64, total: f64| ProgressLine {
            format_id: Some(id.into()),
            downloaded_bytes: Some(done),
            total_bytes: None,
            total_bytes_estimate: Some(total),
            speed: Some(10.5),
        };
        let mut t = Totals {
            expected: Some(1100),
            ..Totals::default()
        };
        let progress = |downloaded, total| Update::Progress {
            downloaded,
            total: Some(total),
            speed: 10,
        };
        assert_eq!(t.update(&line("137", 500.0, 1000.0)), progress(500, 1100));
        assert_eq!(t.update(&line("137", 1000.0, 1000.0)), progress(1000, 1100));
        assert_eq!(t.update(&line("140", 50.0, 120.0)), progress(1050, 1120));
    }

    #[test]
    fn names_social_videos() {
        let title = |json: &str| file_title(serde_json::from_str(json).unwrap());
        for (json, name) in [
            (
                r##"{"title": "#fyp", "extractor_key": "TikTok", "id": "74", "uploader": "davi.b", "channel": "Davi"}"##,
                "tiktok-davi.b-74",
            ),
            (
                r#"{"title": "Video by a", "extractor_key": "Instagram", "id": "C_x-1", "uploader": "Nome", "channel": "nosense.toons"}"#,
                "instagram-nosense.toons-C_x-1",
            ),
            (
                r#"{"title": "51K reactions", "extractor_key": "Facebook", "id": "1118", "uploader": " Maria  da Silva "}"#,
                "facebook-Maria_da_Silva-1118",
            ),
            (
                r#"{"extractor_key": "Twitter", "id": "9", "display_id": "123", "uploader": "Nome", "uploader_id": "alguem"}"#,
                "x-alguem-123",
            ),
            (
                r#"{"extractor_key": "Pinterest", "id": "55", "uploader": null}"#,
                "pinterest-55",
            ),
            (
                r#"{"extractor_key": "Pinterest", "id": "55", "uploader": "美味料理 🍜 𝐀"}"#,
                "pinterest-55",
            ),
            (
                r#"{"extractor_key": "Pinterest", "id": "55", "uploader": "☆ Receitas da Vovó 🍜 - _x_"}"#,
                "pinterest-Receitas_da_Vovó__x_-55",
            ),
            (
                r#"{"title": "Aula 1", "extractor_key": "Youtube", "id": "abc", "uploader": "Canal"}"#,
                "Aula 1",
            ),
        ] {
            assert_eq!(title(json), name);
        }
    }

    #[test]
    fn friendly_errors() {
        assert!(describe_error("Unsupported URL: https://x").contains("não encontrou vídeo"));
        assert!(describe_error("[youtube] a: Private video. Sign in").contains("login"));
        assert!(describe_error("[a] b: No video formats found!").contains("fotos ainda não"));
        assert!(describe_error("[a] b: restrito. Use --cookies para entrar").contains("login"));
        assert!(describe_error("exceeded the rate-limit. Use --cookies").contains("mais tarde"));
        let e = describe_error("[x] falhou; please report this issue on https://…");
        assert!(e.starts_with("[x] falhou (") && !e.contains("please"));
    }
}
