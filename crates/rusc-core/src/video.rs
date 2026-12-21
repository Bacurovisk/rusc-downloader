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

// Marcas das linhas que pedimos ao yt-dlp. Os valores vêm em JSON com escapes
// ASCII, para não depender da página de código do console.
const INFO: &str = "RUSC-INFO ";
const PROGRESS: &str = "RUSC-PROGRESS ";
const FILE: &str = "RUSC-FILE ";

/// O link é a página de um vídeo num site conhecido? Vale para decidir
/// sozinho; em qualquer outro site suportado o usuário escolhe "Vídeo".
pub fn is_video_page(url: &Url) -> bool {
    if !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = ["www.", "m.", "music."]
        .iter()
        .find_map(|p| host.strip_prefix(p))
        .unwrap_or(host);
    let parts: Vec<&str> = url
        .path_segments()
        .map(|s| s.filter(|p| !p.is_empty()).collect())
        .unwrap_or_default();
    let has_query = |key: &str| url.query_pairs().any(|(k, v)| k == key && !v.is_empty());
    match (host, parts.as_slice()) {
        ("youtube.com", ["watch"]) => has_query("v"),
        ("youtube.com", ["shorts" | "live", _]) => true,
        ("youtu.be" | "dai.ly" | "fb.watch" | "clips.twitch.tv" | "vm.tiktok.com", [_]) => true,
        ("vimeo.com", [id, ..]) => id.bytes().all(|b| b.is_ascii_digit()),
        ("dailymotion.com", ["video", _]) => true,
        ("twitch.tv", ["videos", _] | [_, "clip", _]) => true,
        ("tiktok.com", [_, "video", _]) => true,
        ("instagram.com", ["reel", _]) => true,
        ("facebook.com", ["reel", _] | [_, "videos", ..]) => true,
        ("facebook.com", ["watch"]) => has_query("v"),
        _ => false,
    }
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
        "--playlist-items",
        "1",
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
    opt(
        "--print",
        format!("before_dl:{INFO}%(.{{title,filesize,filesize_approx}})j"),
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
                    title: i.title.unwrap_or_default(),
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
    if !status.success() {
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
    if has("Sign in to confirm") || has("login required") || has("Private video") {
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
        ] {
            assert!(!page(u), "{u}");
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
    fn friendly_errors() {
        assert!(describe_error("Unsupported URL: https://x").contains("não encontrou vídeo"));
        assert!(describe_error("[youtube] a: Private video. Sign in").contains("login"));
        let e = describe_error("[x] falhou; please report this issue on https://…");
        assert!(e.starts_with("[x] falhou (") && !e.contains("please"));
    }
}
