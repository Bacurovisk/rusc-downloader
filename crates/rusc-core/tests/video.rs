//! Vídeos de ponta a ponta, com um yt-dlp de mentira (`examples/fake-ytdlp.rs`).

use rusc_core::tools::{Source, Tool, Tools};
use rusc_core::{Engine, Store, http};
use rusc_ipc::{
    AddDownload, DownloadId, DownloadInfo, DownloadStatus, ToolUpdate, ToolsInfo, UpdateCheck,
    VideoQuality,
};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn exe(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

/// O executável de mentira, compilado junto com os testes.
fn fake() -> PathBuf {
    let me = std::env::current_exe().unwrap();
    let path = me
        .parent()
        .and_then(Path::parent)
        .unwrap()
        .join("examples")
        .join(exe("fake-ytdlp"));
    assert!(path.is_file(), "rode `cargo test` sem filtrar por --test");
    path
}

/// Põe os três componentes na pasta própria do Rusc.
fn install_fakes(dir: &Path) {
    for (folder, program) in [
        ("yt-dlp", "yt-dlp"),
        ("ffmpeg", "ffmpeg"),
        ("ffmpeg", "ffprobe"),
        ("deno", "deno"),
    ] {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
        std::fs::copy(fake(), dir.join(folder).join(exe(program))).unwrap();
    }
}

struct Setup {
    engine: Engine,
    tmp: tempfile::TempDir,
}

impl Setup {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let mut settings = Engine::default_settings();
        settings.download_dir = tmp.path().join("dl").to_string_lossy().into_owned();
        let store = Store::open(&tmp.path().join("rusc.db")).unwrap();
        let engine = Engine::new(store, http::build_client().unwrap(), settings).unwrap();
        engine.set_tools(Tools::with_path(tmp.path().join("tools"), Vec::new()));
        engine.start().unwrap();
        Self { engine, tmp }
    }

    fn ready() -> Self {
        let s = Self::new();
        install_fakes(&s.tmp.path().join("tools"));
        s
    }

    fn add(&self, url: &str, video: Option<VideoQuality>) -> DownloadId {
        let heartbeat = self.tmp.path().join("vivo");
        self.engine
            .add(AddDownload {
                url: url.into(),
                referrer: Some(heartbeat.to_string_lossy().into_owned()),
                video,
                ..Default::default()
            })
            .unwrap()
            .id
    }

    async fn wait(&self, id: DownloadId, pred: impl Fn(&DownloadInfo) -> bool) -> DownloadInfo {
        for _ in 0..300 {
            let info = self.engine.get(id).unwrap();
            if pred(&info) {
                return info;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("tempo esgotado: {:?}", self.engine.get(id).unwrap());
    }

    async fn finished(&self, id: DownloadId) -> DownloadInfo {
        self.wait(id, |d| {
            matches!(d.status, DownloadStatus::Completed | DownloadStatus::Failed)
        })
        .await
    }

    fn files(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.tmp.path().join("dl"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn downloads_videos_through_the_queue() {
    let s = Setup::ready();
    // Site conhecido: vira vídeo sozinho, na qualidade padrão.
    let a = s.add("https://www.youtube.com/watch?v=a", None);
    let info = s.finished(a).await;
    assert_eq!(info.status, DownloadStatus::Completed, "{info:?}");
    assert_eq!(info.video, Some(VideoQuality::P1080));
    assert_eq!(info.file_name, "Vídeo_ teste_1.mp4");
    assert_eq!((info.downloaded, info.total_size), (17, Some(17)));
    // Mesmo título não sobrescreve; outro site, com a qualidade escolhida.
    let b = s.add("https://exemplo.com/v/2", Some(VideoQuality::Best));
    assert_eq!(s.finished(b).await.file_name, "Vídeo_ teste_1 (1).mp4");
    let c = s.add("https://exemplo.com/v/3", Some(VideoQuality::Audio));
    assert_eq!(s.finished(c).await.file_name, "Vídeo_ teste_1.mp3");
    // As pastas de trabalho sumiram.
    assert_eq!(
        s.files(),
        [
            "Vídeo_ teste_1 (1).mp4",
            "Vídeo_ teste_1.mp3",
            "Vídeo_ teste_1.mp4"
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn social_posts_become_videos() {
    let s = Setup::ready();
    for url in [
        "https://www.instagram.com/reel/a/",
        "https://x.com/a/status/1",
    ] {
        let info = s.finished(s.add(url, None)).await;
        assert_eq!(info.status, DownloadStatus::Completed, "{info:?}");
        assert_eq!(info.video, Some(VideoQuality::P1080));
    }
    // Só o áudio de um post: o yt-dlp para no primeiro vídeo, com o código 101.
    let id = s.add("https://www.instagram.com/p/a/", Some(VideoQuality::Audio));
    assert_eq!(s.finished(id).await.status, DownloadStatus::Completed);
}

/// Imagens de `/1.jpg` e `/2.jpg` (com 10 e 20 bytes); o resto dá 404.
async fn photo_server() -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = vec![0u8; 4096];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                let (status, len) = match req.split_whitespace().nth(1) {
                    Some(p) if p.starts_with("/1.jpg") => ("200 OK", 10),
                    Some(p) if p.starts_with("/2.jpg") => ("200 OK", 20),
                    _ => ("404 Not Found", 0),
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: image/jpeg\r\n\
                     Content-Length: {len}\r\nConnection: close\r\n\r\n"
                );
                let _ = sock.write_all(head.as_bytes()).await;
                let _ = sock.write_all(&vec![7u8; len]).await;
            });
        }
    });
    port
}

#[tokio::test(flavor = "multi_thread")]
async fn downloads_photos_of_posts() {
    let s = Setup::ready();
    let port = photo_server().await;
    // Uma foto: um arquivo.
    let one = s.add(&format!("https://x.com/ana/status/1?porta={port}"), None);
    let info = s.finished(one).await;
    assert_eq!(info.status, DownloadStatus::Completed, "{info:?}");
    assert_eq!(info.file_name, "x-ana-1.jpg");
    assert_eq!((info.downloaded, info.total_size), (10, Some(10)));
    // Várias: uma pasta, com os vídeos junto e na ordem do post.
    let url = format!("https://www.instagram.com/p/P/?porta={port}");
    let mixed = s.add(&url, None);
    let info = s.finished(mixed).await;
    assert_eq!(info.status, DownloadStatus::Completed, "{info:?}");
    assert_eq!(info.file_name, "instagram-ana.b-P");
    assert_eq!(info.total_size, Some(10 + 5 + 20));
    let again = s.add(&url, None);
    assert_eq!(s.finished(again).await.file_name, "instagram-ana.b-P (1)");
    assert_eq!(
        s.files(),
        ["instagram-ana.b-P", "instagram-ana.b-P (1)", "x-ana-1.jpg"]
    );
    let dir = s.tmp.path().join("dl").join("instagram-ana.b-P (1)");
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "instagram-ana.b-P (1)-1.jpg",
            "instagram-ana.b-P (1)-2.mp4",
            "instagram-ana.b-P (1)-3.jpg"
        ]
    );
    // Apagar leva só o que é do post.
    std::fs::write(dir.join("minha.txt"), b"x").unwrap();
    s.engine.remove(again, true).await.unwrap();
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    s.engine.remove(mixed, true).await.unwrap();
    assert_eq!(s.files(), ["instagram-ana.b-P (1)", "x-ana-1.jpg"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn incomplete_posts_fail() {
    let s = Setup::ready();
    let port = photo_server().await;
    let id = s.add(
        &format!("https://www.instagram.com/p/falha/?porta={port}"),
        None,
    );
    let info = s.finished(id).await;
    assert_eq!(info.status, DownloadStatus::Failed, "{info:?}");
    assert!(s.files().is_empty(), "sem restos: {:?}", s.files());
}

#[tokio::test(flavor = "multi_thread")]
async fn reports_errors() {
    let s = Setup::ready();
    let id = s.add("https://exemplo.com/erro", Some(VideoQuality::Best));
    let info = s.finished(id).await;
    assert_eq!(info.status, DownloadStatus::Failed);
    assert_eq!(
        info.error.as_deref(),
        Some("o yt-dlp não encontrou vídeo neste link")
    );
    let id = s.add("https://exemplo.com/aovivo", Some(VideoQuality::Best));
    let info = s.finished(id).await;
    assert!(info.error.unwrap().contains("ao vivo"));
    assert!(s.files().is_empty(), "sem pastas vazias para trás");
}

#[tokio::test(flavor = "multi_thread")]
async fn pause_stops_every_process_and_resume_continues() {
    let s = Setup::ready();
    let id = s.add("https://exemplo.com/lento", Some(VideoQuality::P720));
    let info = s.wait(id, |d| d.downloaded == 500).await;
    assert_eq!(info.total_size, Some(1200));
    let heartbeat = s.tmp.path().join("vivo");
    let size = || std::fs::metadata(&heartbeat).map_or(0, |m| m.len());
    while size() == 0 {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let info = s.engine.pause(id).await.unwrap();
    assert_eq!(info.status, DownloadStatus::Paused);
    assert_eq!(info.downloaded, 500);
    // O processo iniciado pelo yt-dlp também tem de parar (Job Object; fora do
    // Windows, só usado no desenvolvimento, não há equivalente).
    if cfg!(windows) {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let before = size();
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(size(), before, "sobrou um processo rodando");
    }
    s.engine.resume(id).unwrap();
    assert_eq!(s.finished(id).await.status, DownloadStatus::Completed);
}

#[tokio::test(flavor = "multi_thread")]
async fn waits_for_tools_without_blocking_the_queue() {
    let s = Setup::new();
    let id = s.add("https://youtu.be/a", None);
    let info = s.engine.tools_info().await;
    assert_eq!(info.missing, ["yt-dlp", "ffmpeg", "Deno"]);
    assert!(info.download_size > 0);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(s.engine.get(id).unwrap().status, DownloadStatus::Queued);
    install_fakes(&s.tmp.path().join("tools"));
    s.engine.check_schedules().await;
    assert_eq!(s.finished(id).await.status, DownloadStatus::Completed);
    assert!(s.engine.tools_info().await.missing.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_deletes_the_work_folder() {
    let s = Setup::ready();
    let id = s.add("https://exemplo.com/lento", Some(VideoQuality::P720));
    s.wait(id, |d| d.downloaded == 500).await;
    assert_eq!(s.files(), [format!(".rusc-video-{id}")]);
    s.engine.remove(id, false).await.unwrap();
    assert!(s.files().is_empty());
}

/// Servidor mínimo: `/zip` e `/soma`.
async fn serve(zip: Vec<u8>, sums: String) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let mut req = [0u8; 2048];
            let n = sock.read(&mut req).await.unwrap_or(0);
            let body = if req[..n].starts_with(b"GET /zip") {
                zip.clone()
            } else {
                sums.clone().into_bytes()
            };
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = sock.write_all(head.as_bytes()).await;
            let _ = sock.write_all(&body).await;
        }
    });
    format!("http://{addr}")
}

fn zip_with(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in files {
        w.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        w.write_all(data).unwrap();
    }
    w.finish().unwrap().into_inner()
}

fn hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[tokio::test]
async fn installs_only_verified_packages() {
    let tmp = tempfile::tempdir().unwrap();
    let tools = Tools::with_path(tmp.path().join("tools"), Vec::new());
    let client = http::build_client().unwrap();
    let program = exe("deno");
    for (version, valid) in [("v1", true), ("v2", true), ("v3", false)] {
        let zip = zip_with(&[(program.as_str(), version.as_bytes())]);
        let sum = if valid { hex(&zip) } else { hex(b"outro") };
        let base = serve(zip, format!("{sum}  deno.zip\n")).await;
        let source = Source {
            zip_url: format!("{base}/zip"),
            sums_url: format!("{base}/soma"),
            file: "deno.zip".into(),
        };
        let mut last = (0, 0);
        let r = tools
            .install(&client, Tool::Deno, &source, |d, t| last = (d, t))
            .await;
        assert_eq!(r.is_ok(), valid, "{version}: {r:?}");
        assert!(last.0 > 0 && last.0 == last.1);
    }
    // O pacote adulterado foi recusado: continua a v2, sem sobras.
    let dir = tmp.path().join("tools");
    let now = std::fs::read(dir.join("deno").join(&program)).unwrap();
    assert_eq!(now, b"v2");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);

    // Um caminho que sai da pasta é recusado.
    let zip = zip_with(&[("../fora.txt", b"x"), (program.as_str(), b"v4")]);
    let base = serve(zip.clone(), hex(&zip)).await;
    let source = Source {
        zip_url: format!("{base}/zip"),
        sums_url: format!("{base}/soma"),
        file: "deno.zip".into(),
    };
    let r = tools.install(&client, Tool::Deno, &source, |_, _| {}).await;
    assert!(r.is_err());
    assert!(!dir.join("fora.txt").exists());
}

/// GitHub de mentira: só o yt-dlp `latest`, com o pacote; conta os downloads.
async fn fake_github(latest: &'static str) -> (String, Arc<AtomicUsize>) {
    let program = std::fs::read(fake()).unwrap();
    let zip = zip_with(&[(exe("yt-dlp").as_str(), &program)]);
    let sums = format!("{}  yt-dlp_win.zip\n", hex(&zip));
    let downloads = Arc::new(AtomicUsize::new(0));
    let count = downloads.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let mut req = [0u8; 2048];
            let n = sock.read(&mut req).await.unwrap_or(0);
            let req = String::from_utf8_lossy(&req[..n]).into_owned();
            let path = req.split_whitespace().nth(1).unwrap_or("");
            let mut location = String::new();
            let mut status = "200 OK";
            let mut body: &[u8] = b"";
            if let Some(file) = path.strip_prefix("/yt-dlp/yt-dlp/releases/latest/download/") {
                status = "302 Found";
                location =
                    format!("Location: /yt-dlp/yt-dlp/releases/download/{latest}/{file}\r\n");
            } else if path.ends_with("/yt-dlp_win.zip") {
                count.fetch_add(1, Ordering::SeqCst);
                body = &zip;
            } else {
                body = sums.as_bytes();
            }
            let head = format!(
                "HTTP/1.1 {status}\r\n{location}Content-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = sock.write_all(head.as_bytes()).await;
            let _ = sock.write_all(body).await;
        }
    });
    (format!("http://{addr}"), downloads)
}

/// Componentes do "PC" (o yt-dlp de mentira é a versão 2026.01.02).
fn setup_with_github(github: String) -> Setup {
    let s = Setup::new();
    let pc = s.tmp.path().join("pc");
    install_fakes(&pc);
    let path = ["yt-dlp", "ffmpeg", "deno"].map(|d| pc.join(d)).to_vec();
    s.engine
        .set_tools(Tools::with_path(s.tmp.path().join("tools"), path).with_github(github));
    s
}

async fn wait_tools(s: &Setup, pred: impl Fn(&ToolsInfo) -> bool) -> ToolsInfo {
    for _ in 0..200 {
        let info = s.engine.tools_info().await;
        if pred(&info) {
            return info;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("tempo esgotado: {:?}", s.engine.tools_info().await);
}

#[tokio::test(flavor = "multi_thread")]
async fn update_downloads_nothing_when_current() {
    let (github, downloads) = fake_github("2026.01.02").await;
    let s = setup_with_github(github);
    s.engine.update_tools().unwrap();
    let info = wait_tools(&s, |t| t.check == UpdateCheck::Done).await;
    assert!(info.updates.is_empty());
    assert_eq!(info.ytdlp_version.as_deref(), Some("2026.01.02"));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(s.engine.tools_info().await.installing.is_none());
    assert_eq!(downloads.load(Ordering::SeqCst), 0);
    assert!(!s.tmp.path().join("tools").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn automatic_check_only_tells() {
    let (github, downloads) = fake_github("2026.03.04").await;
    let s = setup_with_github(github);
    assert!(s.engine.check_updates().await);
    let info = s.engine.tools_info().await;
    assert_eq!(
        info.updates,
        [ToolUpdate {
            name: "yt-dlp".into(),
            current: "2026.01.02".into(),
            latest: "2026.03.04".into(),
        }]
    );
    assert_eq!(downloads.load(Ordering::SeqCst), 0);

    // Com um vídeo baixando, o botão não troca o programa em uso.
    let id = s.add("https://exemplo.com/lento", Some(VideoQuality::P720));
    s.wait(id, |d| d.downloaded == 500).await;
    s.engine.update_tools().unwrap();
    let info = wait_tools(&s, |t| t.error.is_some()).await;
    assert!(info.error.unwrap().contains("pause os vídeos"));
    assert_eq!(downloads.load(Ordering::SeqCst), 0);

    // Pausado, baixa e instala na pasta do Rusc.
    s.engine.pause(id).await.unwrap();
    s.engine.update_tools().unwrap();
    let own = s
        .tmp
        .path()
        .join("tools")
        .join("yt-dlp")
        .join(exe("yt-dlp"));
    wait_tools(&s, |t| t.installing.is_none() && own.is_file()).await;
    assert_eq!(downloads.load(Ordering::SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn failed_check_is_reported() {
    // Porta fechada: sem conexão.
    let s = setup_with_github("http://127.0.0.1:9".into());
    assert!(!s.engine.check_updates().await);
    let info = s.engine.tools_info().await;
    assert_eq!(info.check, UpdateCheck::Failed);
    assert!(info.updates.is_empty() && info.error.is_none());
}
