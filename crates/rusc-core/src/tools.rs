//! Componentes de vídeo: yt-dlp, ffmpeg (com ffprobe) e Deno.
//!
//! O Rusc usa os que já existem no PC (na `PATH`) e, só quando o usuário
//! manda, baixa os que faltam das páginas oficiais no GitHub para a pasta de
//! dados dele. Todo download é conferido pelo SHA-256 publicado junto.
//!
//! Do yt-dlp usamos o pacote `yt-dlp_win.zip`, e não o `yt-dlp.exe` único:
//! este se descompacta em `%TEMP%` a cada execução (mais lento) e deixa
//! esses arquivos para trás quando é interrompido.

use anyhow::{Context, Result, anyhow, bail};
use futures_util::StreamExt;
use reqwest::{Client, Url, header};
use rusc_i18n::t;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::{http, proc};

/// Maior arquivo de somas aceito (os reais têm poucos KB).
const MAX_SUMS: usize = 256 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tool {
    YtDlp,
    Ffmpeg,
    /// Motor de JavaScript que o yt-dlp exige para o YouTube.
    Deno,
}

/// De onde baixar um componente.
#[derive(Debug, Clone)]
pub struct Source {
    pub zip_url: String,
    pub sums_url: String,
    /// Nome do zip dentro do arquivo de somas.
    pub file: String,
}

impl Tool {
    pub const ALL: [Self; 3] = [Self::YtDlp, Self::Ffmpeg, Self::Deno];

    pub fn name(self) -> &'static str {
        match self {
            Self::YtDlp => "yt-dlp",
            Self::Ffmpeg => "ffmpeg",
            Self::Deno => "Deno",
        }
    }

    /// Subpasta dentro da pasta de componentes.
    fn folder(self) -> &'static str {
        match self {
            Self::YtDlp => "yt-dlp",
            Self::Ffmpeg => "ffmpeg",
            Self::Deno => "deno",
        }
    }

    /// Programas que precisam existir, todos na mesma pasta. O primeiro é o principal.
    fn programs(self) -> &'static [&'static str] {
        match self {
            Self::YtDlp => &["yt-dlp"],
            Self::Ffmpeg => &["ffmpeg", "ffprobe"],
            Self::Deno => &["deno"],
        }
    }

    /// Tamanho aproximado do zip, para avisar antes de baixar.
    pub fn approx_size(self) -> u64 {
        const MB: u64 = 1024 * 1024;
        match self {
            Self::YtDlp => 23 * MB,
            Self::Ffmpeg => 89 * MB,
            Self::Deno => 42 * MB,
        }
    }

    fn source(self, github: &str) -> Source {
        let (base, file, sums) = match self {
            Self::YtDlp => (
                "yt-dlp/yt-dlp/releases/latest/download",
                "yt-dlp_win.zip",
                "SHA2-256SUMS",
            ),
            // A variante "shared" tem menos da metade do tamanho da comum.
            Self::Ffmpeg => (
                "yt-dlp/FFmpeg-Builds/releases/download/latest",
                "ffmpeg-master-latest-win64-gpl-shared.zip",
                "checksums.sha256",
            ),
            Self::Deno => (
                "denoland/deno/releases/latest/download",
                "deno-x86_64-pc-windows-msvc.zip",
                "deno-x86_64-pc-windows-msvc.zip.sha256sum",
            ),
        };
        Source {
            zip_url: format!("{github}/{base}/{file}"),
            sums_url: format!("{github}/{base}/{sums}"),
            file: file.to_owned(),
        }
    }

    /// Componentes em que vale procurar versão nova. O ffmpeg fica de fora: o
    /// pacote é refeito quase todo dia, sem número de versão, e um antigo
    /// continua funcionando; não compensa baixar 90 MB de novo.
    pub const UPDATABLE: [Self; 2] = [Self::YtDlp, Self::Deno];

    /// Onde gravar um arquivo do zip (relativo à pasta do componente);
    /// `None` = não é necessário.
    fn keep(self, entry: &Path) -> Option<PathBuf> {
        match self {
            Self::YtDlp | Self::Deno => Some(entry.to_owned()),
            // `ffmpeg-xxx/bin/*`, menos o reprodutor.
            Self::Ffmpeg => {
                let name = entry.file_name()?;
                let in_bin = entry.parent()?.file_name()? == "bin";
                (in_bin && name != "ffplay.exe").then(|| PathBuf::from(name))
            }
        }
    }
}

fn exe_name(program: &str) -> String {
    format!("{program}{}", std::env::consts::EXE_SUFFIX)
}

/// Os três componentes, prontos para usar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub ytdlp: PathBuf,
    /// Pasta com `ffmpeg` e `ffprobe`.
    pub ffmpeg_dir: PathBuf,
    pub deno: PathBuf,
}

/// Onde procurar e instalar os componentes.
#[derive(Debug, Clone)]
pub struct Tools {
    /// Pasta própria do Rusc.
    dir: PathBuf,
    /// Pastas do PC (a `PATH`).
    path: Vec<PathBuf>,
    /// Endereço do GitHub (outro só nos testes).
    github: String,
    /// Os pacotes são os do Windows; em outro sistema não servem.
    installable: bool,
}

impl Tools {
    pub fn new(dir: PathBuf) -> Self {
        let path = std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).collect())
            .unwrap_or_default();
        Self::with_path(dir, path)
    }

    /// Como [`Tools::new`], com as pastas do PC escolhidas (para testes).
    pub fn with_path(dir: PathBuf, path: Vec<PathBuf>) -> Self {
        Self {
            dir,
            // Entradas relativas ("." por exemplo) dependeriam da pasta atual.
            path: path.into_iter().filter(|p| p.is_absolute()).collect(),
            github: "https://github.com".to_owned(),
            installable: cfg!(windows),
        }
    }

    /// Usa um servidor de mentira no lugar do GitHub (para testes).
    #[doc(hidden)]
    pub fn with_github(mut self, github: String) -> Self {
        self.github = github;
        self.installable = true;
        self
    }

    pub fn installable(&self) -> bool {
        self.installable
    }

    pub fn source(&self, tool: Tool) -> Source {
        tool.source(&self.github)
    }

    /// Versão mais nova publicada.
    pub async fn latest_version(&self, tool: Tool) -> Result<String> {
        latest_release(&self.source(tool).zip_url).await
    }

    /// Pasta em que o componente está: a do Rusc primeiro (só existe se o
    /// usuário mandou baixar), depois as do PC.
    fn locate(&self, tool: Tool) -> Option<PathBuf> {
        let complete = |d: &Path| {
            tool.programs()
                .iter()
                .all(|p| d.join(exe_name(p)).is_file())
        };
        std::iter::once(&self.dir.join(tool.folder()))
            .chain(&self.path)
            .find(|d| complete(d))
            .cloned()
    }

    /// Executável principal do componente, se ele existir.
    pub fn program(&self, tool: Tool) -> Option<PathBuf> {
        Some(self.locate(tool)?.join(exe_name(tool.programs()[0])))
    }

    /// O componente em uso é a cópia baixada pelo Rusc (e não uma do PC)?
    pub fn is_own(&self, tool: Tool) -> bool {
        self.locate(tool).is_some_and(|d| d.starts_with(&self.dir))
    }

    pub fn missing(&self) -> Vec<Tool> {
        Tool::ALL
            .into_iter()
            .filter(|&t| self.locate(t).is_none())
            .collect()
    }

    /// Os caminhos, se não faltar nenhum.
    pub fn find(&self) -> Option<Found> {
        Some(Found {
            ytdlp: self.program(Tool::YtDlp)?,
            ffmpeg_dir: self.locate(Tool::Ffmpeg)?,
            deno: self.program(Tool::Deno)?,
        })
    }

    /// Baixa, confere e instala na pasta do Rusc, trocando a versão anterior.
    /// `progress` recebe (bytes baixados, total ou 0).
    pub async fn install(
        &self,
        client: &Client,
        tool: Tool,
        source: &Source,
        mut progress: impl FnMut(u64, u64),
    ) -> Result<()> {
        tokio::fs::create_dir_all(&self.dir)
            .await
            .with_context(|| t!("não foi possível criar {path}", path = self.dir.display()))?;
        let expected = fetch_sum(client, source).await?;
        let zip = self.dir.join(format!("{}.zip.tmp", tool.folder()));
        let result = async {
            let mut hash = Sha256::new();
            fetch_file(client, &source.zip_url, &zip, &mut progress, |chunk| {
                hash.update(chunk);
            })
            .await?;
            if hash.finalize()[..] != expected {
                bail!(t!(
                    "o arquivo baixado não confere com o SHA-256 oficial; tente de novo"
                ));
            }
            let (dir, zip) = (self.dir.clone(), zip.clone());
            tokio::task::spawn_blocking(move || unpack(&dir, tool, &zip)).await?
        }
        .await;
        let _ = tokio::fs::remove_file(&zip).await;
        result.with_context(|| t!("falha ao instalar o {tool}", tool = tool.name()))
    }
}

/// Versão para a qual aponta um link `.../releases/latest/download/...` do
/// GitHub. Ele redireciona para o da versão: basta ler o endereço, sem baixar nada.
pub(crate) async fn latest_release(url: &str) -> Result<String> {
    let client = http::build_no_redirect_client()?;
    let resp = client
        .head(url)
        .send()
        .await
        .with_context(|| t!("não foi possível consultar o GitHub"))?;
    resp.headers()
        .get(header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|l| resp.url().join(l).ok())
        .and_then(|url| version_in(&url))
        .with_context(|| {
            t!(
                "resposta inesperada do GitHub ({status})",
                status = resp.status()
            )
        })
}

/// `.../releases/download/v2.9.9/arquivo.zip` → `2.9.9`.
fn version_in(url: &Url) -> Option<String> {
    let mut parts = url.path_segments()?;
    parts.find(|p| *p == "releases")?;
    parts.next().filter(|p| *p == "download")?;
    clean_version(parts.next()?)
}

/// Tira o "v" da frente; `None` se não parece uma versão.
fn clean_version(s: &str) -> Option<String> {
    let v = s.strip_prefix('v').unwrap_or(s);
    (v.len() <= 40 && v.starts_with(|c: char| c.is_ascii_digit())).then(|| v.to_owned())
}

/// `latest` é mais nova que `current`? Compara os números, um a um.
pub fn is_newer(latest: &str, current: &str) -> bool {
    let numbers = |v: &str| -> Vec<u64> {
        v.split(|c: char| !c.is_ascii_digit())
            .filter_map(|n| n.parse().ok())
            .collect()
    };
    numbers(latest) > numbers(current)
}

/// Versão informada pelo próprio programa: "2026.12.12" (yt-dlp) ou
/// "deno 2.9.9 (stable, ...)".
pub async fn version(exe: &Path) -> Option<String> {
    let mut cmd = proc::command(exe);
    cmd.arg("--version");
    let (child, _tree) = proc::spawn(&mut cmd).ok()?;
    let out = tokio::time::timeout(Duration::from_secs(30), child.wait_with_output())
        .await
        .ok()?
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let first = text.lines().next().filter(|_| out.status.success())?;
    first.split_whitespace().find_map(clean_version)
}

/// SHA-256 publicado para o arquivo.
async fn fetch_sum(client: &Client, source: &Source) -> Result<[u8; 32]> {
    let text = fetch_text(client, &source.sums_url, MAX_SUMS)
        .await
        .with_context(|| t!("não foi possível obter as somas SHA-256"))?;
    parse_sum(&text, &source.file)
        .ok_or_else(|| anyhow!(t!("SHA-256 de {file} não publicado", file = source.file)))
}

/// Baixa um texto pequeno; recusa se passar de `max` bytes.
pub(crate) async fn fetch_text(client: &Client, url: &str, max: usize) -> Result<String> {
    let resp = client.get(url).send().await?.error_for_status()?;
    let mut body = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        body.extend_from_slice(&chunk?);
        if body.len() > max {
            bail!(t!("arquivo grande demais"));
        }
    }
    Ok(String::from_utf8_lossy(&body).into_owned())
}

/// Acha a soma do arquivo no formato `soma  nome` ou, se o texto trouxer uma
/// única soma (é o caso do Deno), ela mesma.
fn parse_sum(text: &str, file: &str) -> Option<[u8; 32]> {
    let sums = || {
        text.lines().flat_map(|line| {
            line.split_whitespace()
                .filter_map(parse_hex)
                .map(move |sum| (line, sum))
        })
    };
    sums()
        .find(|(line, _)| {
            line.split_whitespace()
                .any(|w| w.trim_start_matches('*') == file)
        })
        .or_else(|| {
            let mut all = sums();
            let only = all.next()?;
            all.next().is_none().then_some(only)
        })
        // Uma soma única que diz ser de outro arquivo não serve.
        .filter(|(line, _)| line.contains(file) || line.split_whitespace().count() != 2)
        .map(|(_, sum)| sum)
}

fn parse_hex(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

/// Baixa para o disco, sem acumular na RAM. `check` recebe cada pedaço, para
/// quem chamou conferir o conteúdo.
pub(crate) async fn fetch_file(
    client: &Client,
    url: &str,
    to: &Path,
    progress: &mut impl FnMut(u64, u64),
    mut check: impl FnMut(&[u8]),
) -> Result<()> {
    use tokio::io::AsyncWriteExt;
    let resp = client
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .with_context(|| t!("não foi possível baixar do GitHub"))?;
    let total = resp.content_length().unwrap_or(0);
    let mut file = tokio::fs::File::create(to)
        .await
        .with_context(|| t!("não foi possível criar {path}", path = to.display()))?;
    let mut done = 0u64;
    progress(0, total);
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.with_context(|| t!("a conexão caiu durante o download"))?;
        check(&chunk);
        file.write_all(&chunk)
            .await
            .with_context(|| t!("falha ao gravar"))?;
        done += chunk.len() as u64;
        progress(done, total);
    }
    file.flush().await.with_context(|| t!("falha ao gravar"))?;
    Ok(())
}

/// Extrai para uma pasta nova e só no fim a põe no lugar da antiga.
fn unpack(base: &Path, tool: Tool, zip: &Path) -> Result<()> {
    let target = base.join(tool.folder());
    let fresh = base.join(format!("{}.new", tool.folder()));
    let old = base.join(format!("{}.old", tool.folder()));
    // Sobras de uma instalação interrompida.
    remove_dir(&fresh)?;
    remove_dir(&old)?;
    std::fs::create_dir_all(&fresh)?;

    let mut archive = zip::ZipArchive::new(File::open(zip)?).with_context(|| t!("zip inválido"))?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if !entry.is_file() {
            continue;
        }
        // `enclosed_name` recusa caminhos que sairiam da pasta ("../").
        let name = entry
            .enclosed_name()
            .with_context(|| t!("zip com caminho inválido"))?;
        let Some(rel) = tool.keep(&name) else {
            continue;
        };
        let path = fresh.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = File::create(&path)?;
        io::copy(&mut entry, &mut out).with_context(|| t!("falha ao extrair"))?;
        out.flush()?;
    }
    if let Some(p) = tool
        .programs()
        .iter()
        .find(|p| !fresh.join(format!("{p}.exe")).is_file() && !fresh.join(p).is_file())
    {
        bail!(t!("o pacote baixado não tem o programa {p}", p));
    }

    let had_old = target.exists();
    if had_old {
        retry(|| std::fs::rename(&target, &old))
            .with_context(|| t!("a versão atual está em uso"))?;
    }
    if let Err(e) = retry(|| std::fs::rename(&fresh, &target)) {
        if had_old {
            let _ = std::fs::rename(&old, &target);
        }
        return Err(e).with_context(|| t!("não foi possível concluir a instalação"));
    }
    let _ = remove_dir(&old);
    Ok(())
}

/// Apaga a pasta, se existir.
pub fn remove_dir(dir: &Path) -> io::Result<()> {
    retry(|| match std::fs::remove_dir_all(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        r => r,
    })
}

/// No Windows, o antivírus e processos que acabaram de ser encerrados seguram
/// os arquivos por instantes: insiste por até ~2 s.
fn retry(mut f: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    for _ in 0..10 {
        match f() {
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied || is_sharing(&e) => {
                std::thread::sleep(Duration::from_millis(200));
            }
            r => return r,
        }
    }
    f()
}

/// `ERROR_SHARING_VIOLATION` ou `ERROR_DIR_NOT_EMPTY` (exclusão pendente).
fn is_sharing(e: &io::Error) -> bool {
    cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 145))
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "838224680e56894d2873fad6441c29a6f52641d96f7ecfd03dd3c799be53a9d7";
    const B: &str = "90C1380673D50CF1E5D864328E04036C2199D08EA4205A165DDB386FA9364E1F";

    #[test]
    fn finds_sums() {
        let list = format!("{B}  outro.zip\n{A}  yt-dlp_win.zip\n");
        assert_eq!(parse_sum(&list, "yt-dlp_win.zip"), parse_hex(A));
        assert_eq!(parse_sum(&list, "yt-dlp_win"), None);
        assert_eq!(parse_sum(&format!("{A}  outro.zip"), "a.zip"), None);
        assert_eq!(parse_sum(&format!("{A} *a.zip"), "a.zip"), parse_hex(A));
        // Formato do Deno (saída do Get-FileHash).
        let deno = format!(
            "\r\nAlgorithm : SHA256\r\nHash      : {B}\r\nPath      : C:\\a\\deno.zip\r\n\r\n"
        );
        assert_eq!(parse_sum(&deno, "deno.zip"), parse_hex(B));
        assert_eq!(parse_sum("nada aqui", "a.zip"), None);
    }

    #[test]
    fn reads_and_compares_versions() {
        let v = |u: &str| version_in(&Url::parse(u).unwrap());
        let base = "https://github.com/a/b/releases/download";
        assert_eq!(v(&format!("{base}/v2.9.9/x.zip")).as_deref(), Some("2.9.9"));
        assert_eq!(
            v(&format!("{base}/2026.12.12/x.zip")).as_deref(),
            Some("2026.12.12")
        );
        assert_eq!(v(&format!("{base}/latest/x.zip")), None);
        assert_eq!(v("https://github.com/login"), None);
        assert!(is_newer("2026.12.20", "2026.12.12"));
        assert!(is_newer("2.10.0", "2.9.9"));
        assert!(!is_newer("2.9.9", "2.9.9"));
        // Versão "nightly", mais nova que a estável do mesmo dia.
        assert!(!is_newer("2026.12.12", "2026.12.12.233000"));
    }

    #[test]
    fn keeps_only_what_ffmpeg_needs() {
        let keep = |p: &str| Tool::Ffmpeg.keep(Path::new(p));
        assert_eq!(keep("x/bin/ffmpeg.exe"), Some("ffmpeg.exe".into()));
        assert_eq!(keep("x/bin/avcodec-63.dll"), Some("avcodec-63.dll".into()));
        assert_eq!(keep("x/bin/ffplay.exe"), None);
        assert_eq!(keep("x/doc/ffmpeg.html"), None);
        assert_eq!(keep("LICENSE"), None);
    }

    fn touch(dir: &Path, program: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join(exe_name(program)), b"x").unwrap();
    }

    #[test]
    fn prefers_own_copy_then_path() {
        let tmp = tempfile::tempdir().unwrap();
        let (own, pc) = (tmp.path().join("tools"), tmp.path().join("pc"));
        let tools = Tools::with_path(own.clone(), vec![PathBuf::from("."), pc.clone()]);
        assert_eq!(tools.missing(), Tool::ALL);
        touch(&pc, "yt-dlp");
        touch(&pc, "deno");
        touch(&pc, "ffmpeg");
        assert_eq!(tools.missing(), [Tool::Ffmpeg], "falta o ffprobe");
        assert_eq!(tools.find(), None);
        touch(&pc, "ffprobe");
        let found = tools.find().unwrap();
        assert_eq!(found.ytdlp, pc.join(exe_name("yt-dlp")));
        assert_eq!(found.ffmpeg_dir, pc);
        touch(&own.join("yt-dlp"), "yt-dlp");
        assert!(tools.is_own(Tool::YtDlp) && !tools.is_own(Tool::Deno));
    }
}
