//! Testes de ponta a ponta com um servidor HTTP mínimo local.

use rusc_core::{Engine, Store, http};
use rusc_ipc::{AddDownload, DownloadId, DownloadInfo, DownloadStatus, Settings, SettingsPatch};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const SIZE: usize = 5 * 1024 * 1024 + 123;

fn test_data() -> Arc<Vec<u8>> {
    Arc::new((0..SIZE).map(|i| (i * 31 % 251) as u8).collect())
}

/// Servidor HTTP/1.1 de teste. `ranges = false` ignora o cabeçalho Range.
async fn serve(data: Arc<Vec<u8>>, ranges: bool) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                return;
            };
            let data = data.clone();
            tokio::spawn(async move {
                let mut req = Vec::new();
                let mut b = [0u8; 1024];
                while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                    match sock.read(&mut b).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => req.extend_from_slice(&b[..n]),
                    }
                }
                let req = String::from_utf8_lossy(&req).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("/").to_owned();
                if path.starts_with("/missing") {
                    let _ = sock
                        .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        .await;
                    return;
                }
                // Só responde a quem manda a mesma sessão do "navegador".
                let lower = req.to_ascii_lowercase();
                if path.starts_with("/private")
                    && !(lower.contains("\r\ncookie: sessao=abc\r\n")
                        && lower.contains("\r\nuser-agent: navegadorteste/1.0\r\n")
                        && lower.contains("\r\nreferer: https://pagina.exemplo/\r\n"))
                {
                    let _ = sock
                        .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        .await;
                    return;
                }
                let range = req.lines().find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("range: bytes=")
                        .map(str::to_owned)
                });
                let (status, start, end) = match (ranges, range) {
                    (true, Some(r)) => {
                        let (s, e) = r.trim().split_once('-').unwrap();
                        let s: usize = s.parse().unwrap();
                        let e: usize = if e.is_empty() {
                            SIZE - 1
                        } else {
                            e.parse::<usize>().unwrap().min(SIZE - 1)
                        };
                        ("206 Partial Content", s, e)
                    }
                    _ => ("200 OK", 0, SIZE - 1),
                };
                let mut head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nETag: \"v1\"\r\nContent-Disposition: attachment; filename=\"teste.bin\"\r\nConnection: close\r\n",
                    end - start + 1
                );
                if status.starts_with("206") {
                    head.push_str(&format!("Content-Range: bytes {start}-{end}/{SIZE}\r\n"));
                }
                head.push_str("\r\n");
                if sock.write_all(head.as_bytes()).await.is_err() {
                    return;
                }
                for chunk in data[start..=end].chunks(64 * 1024) {
                    if sock.write_all(chunk).await.is_err() {
                        return;
                    }
                }
            });
        }
    });
    format!("http://{addr}")
}

fn settings(dir: &Path) -> Settings {
    Settings {
        download_dir: dir.to_string_lossy().into_owned(),
        max_concurrent: 3,
        default_connections: 4,
        speed_limit: 0,
    }
}

fn engine(db: &Path, dir: &Path) -> Engine {
    let e = Engine::new(
        Store::open(db).unwrap(),
        http::build_client().unwrap(),
        settings(dir),
    )
    .unwrap();
    e.start().unwrap();
    e
}

async fn wait_for(
    e: &Engine,
    id: DownloadId,
    what: &str,
    pred: impl Fn(&DownloadInfo) -> bool,
) -> DownloadInfo {
    for _ in 0..300 {
        let info = e.get(id).unwrap();
        if pred(&info) {
            return info;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("tempo esgotado esperando {what}: {:?}", e.get(id).unwrap());
}

fn add(e: &Engine, url: String) -> DownloadId {
    e.add(AddDownload {
        url,
        ..Default::default()
    })
    .unwrap()
    .id
}

#[tokio::test(flavor = "multi_thread")]
async fn multi_connection_download() {
    let tmp = tempfile::tempdir().unwrap();
    let data = test_data();
    let base = serve(data.clone(), true).await;
    let e = engine(&tmp.path().join("db.sqlite"), tmp.path());
    let id = add(&e, format!("{base}/arquivo"));
    let info = wait_for(&e, id, "conclusão", |i| {
        i.status == DownloadStatus::Completed
    })
    .await;
    assert_eq!(info.file_name, "teste.bin");
    assert!(info.resumable);
    assert_eq!(info.total_size, Some(SIZE as u64));
    assert_eq!(info.downloaded, SIZE as u64);
    let got = std::fs::read(tmp.path().join("teste.bin")).unwrap();
    assert!(got == *data, "conteúdo diferente");
    assert!(!tmp.path().join("teste.bin.rusc-part").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn server_without_ranges() {
    let tmp = tempfile::tempdir().unwrap();
    let data = test_data();
    let base = serve(data.clone(), false).await;
    let e = engine(&tmp.path().join("db.sqlite"), tmp.path());
    let id = add(&e, format!("{base}/x"));
    let info = wait_for(&e, id, "conclusão", |i| {
        i.status == DownloadStatus::Completed
    })
    .await;
    assert!(!info.resumable);
    assert!(std::fs::read(tmp.path().join("teste.bin")).unwrap() == *data);
}

#[tokio::test(flavor = "multi_thread")]
async fn same_name_gets_suffix() {
    let tmp = tempfile::tempdir().unwrap();
    let base = serve(test_data(), true).await;
    let e = engine(&tmp.path().join("db.sqlite"), tmp.path());
    std::fs::write(tmp.path().join("teste.bin"), b"ja existe").unwrap();
    let id = add(&e, format!("{base}/a"));
    let info = wait_for(&e, id, "conclusão", |i| {
        i.status == DownloadStatus::Completed
    })
    .await;
    assert_eq!(info.file_name, "teste (1).bin");
    assert_eq!(
        std::fs::read(tmp.path().join("teste.bin")).unwrap(),
        b"ja existe"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn pause_and_resume() {
    let tmp = tempfile::tempdir().unwrap();
    let data = test_data();
    let base = serve(data.clone(), true).await;
    let e = engine(&tmp.path().join("db.sqlite"), tmp.path());
    e.set_settings(SettingsPatch {
        speed_limit: Some(1024 * 1024),
        ..Default::default()
    })
    .unwrap();
    let id = add(&e, format!("{base}/a"));
    wait_for(&e, id, "progresso", |i| i.downloaded > 300 * 1024).await;
    let paused = e.pause(id).await.unwrap();
    assert_eq!(paused.status, DownloadStatus::Paused);
    assert!(paused.downloaded > 0 && paused.downloaded < SIZE as u64);
    assert!(tmp.path().join("teste.bin.rusc-part").exists());
    let at_pause = paused.downloaded;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        e.get(id).unwrap().downloaded,
        at_pause,
        "não deve avançar pausado"
    );

    e.set_settings(SettingsPatch {
        speed_limit: Some(0),
        ..Default::default()
    })
    .unwrap();
    e.resume(id).unwrap();
    wait_for(&e, id, "conclusão", |i| {
        i.status == DownloadStatus::Completed
    })
    .await;
    assert!(std::fs::read(tmp.path().join("teste.bin")).unwrap() == *data);
}

#[tokio::test(flavor = "multi_thread")]
async fn resumes_after_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("db.sqlite");
    let data = test_data();
    let base = serve(data.clone(), true).await;

    let first = engine(&db, tmp.path());
    first
        .set_settings(SettingsPatch {
            speed_limit: Some(1024 * 1024),
            ..Default::default()
        })
        .unwrap();
    let id = add(&first, format!("{base}/a"));
    wait_for(&first, id, "progresso", |i| i.downloaded > 300 * 1024).await;
    first.shutdown().await; // como fechar o núcleo no meio do download
    drop(first);

    let second = Engine::new(
        Store::open(&db).unwrap(),
        http::build_client().unwrap(),
        settings(tmp.path()),
    )
    .unwrap();
    let before = second.get(id).unwrap();
    assert_eq!(before.status, DownloadStatus::Downloading);
    assert!(before.downloaded > 0, "progresso deveria ter sido salvo");
    second
        .set_settings(SettingsPatch {
            speed_limit: Some(0),
            ..Default::default()
        })
        .unwrap();
    second.start().unwrap();
    wait_for(&second, id, "conclusão", |i| {
        i.status == DownloadStatus::Completed
    })
    .await;
    assert!(std::fs::read(tmp.path().join("teste.bin")).unwrap() == *data);
}

#[tokio::test(flavor = "multi_thread")]
async fn not_found_fails_with_hint() {
    let tmp = tempfile::tempdir().unwrap();
    let base = serve(test_data(), true).await;
    let e = engine(&tmp.path().join("db.sqlite"), tmp.path());
    let id = add(&e, format!("{base}/missing"));
    let info = wait_for(&e, id, "falha", |i| i.status == DownloadStatus::Failed).await;
    assert!(info.error.unwrap().contains("Atualizar link"));
}

#[tokio::test(flavor = "multi_thread")]
async fn refresh_url_recovers_failed_download() {
    let tmp = tempfile::tempdir().unwrap();
    let data = test_data();
    let base = serve(data.clone(), true).await;
    let e = engine(&tmp.path().join("db.sqlite"), tmp.path());
    let id = add(&e, format!("{base}/missing"));
    wait_for(&e, id, "falha", |i| i.status == DownloadStatus::Failed).await;
    e.refresh_url(id, &format!("{base}/novo")).await.unwrap();
    wait_for(&e, id, "conclusão", |i| {
        i.status == DownloadStatus::Completed
    })
    .await;
    assert!(std::fs::read(tmp.path().join("teste.bin")).unwrap() == *data);
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_non_http() {
    let tmp = tempfile::tempdir().unwrap();
    let e = engine(&tmp.path().join("db.sqlite"), tmp.path());
    assert!(
        e.add(AddDownload {
            url: "file:///C:/Windows/win.ini".into(),
            ..Default::default()
        })
        .is_err()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn pause_all_and_resume_all() {
    let tmp = tempfile::tempdir().unwrap();
    let data = test_data();
    let base = serve(data.clone(), true).await;
    let e = engine(&tmp.path().join("db.sqlite"), tmp.path());
    e.set_settings(SettingsPatch {
        speed_limit: Some(512 * 1024),
        max_concurrent: Some(1),
        ..Default::default()
    })
    .unwrap();
    // Um baixando e dois na fila.
    let ids: Vec<_> = (0..3).map(|i| add(&e, format!("{base}/{i}"))).collect();
    wait_for(&e, ids[0], "progresso", |i| i.downloaded > 0).await;

    assert_eq!(e.pause_all().await.unwrap(), 3);
    tokio::time::sleep(Duration::from_millis(200)).await;
    for &id in &ids {
        assert_eq!(e.get(id).unwrap().status, DownloadStatus::Paused, "{id}");
    }

    e.set_settings(SettingsPatch {
        speed_limit: Some(0),
        max_concurrent: Some(3),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(e.resume_all().unwrap(), 3);
    for &id in &ids {
        wait_for(&e, id, "conclusão", |i| {
            i.status == DownloadStatus::Completed
        })
        .await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn sends_browser_cookies_and_user_agent() {
    let tmp = tempfile::tempdir().unwrap();
    let data = test_data();
    let base = serve(data.clone(), true).await;
    let e = engine(&tmp.path().join("db.sqlite"), tmp.path());

    let anon = add(&e, format!("{base}/private/x"));
    let failed = wait_for(&e, anon, "falha", |i| i.status == DownloadStatus::Failed).await;
    assert!(failed.error.unwrap().contains("403"));

    let id = e
        .add(AddDownload {
            url: format!("{base}/private/y"),
            referrer: Some("https://pagina.exemplo/".into()),
            cookies: Some("sessao=abc".into()),
            user_agent: Some("NavegadorTeste/1.0".into()),
            file_name: Some("capturado.bin".into()),
            ..Default::default()
        })
        .unwrap()
        .id;
    let done = wait_for(&e, id, "conclusão", |i| {
        i.status == DownloadStatus::Completed
    })
    .await;
    assert_eq!(done.file_name, "capturado.bin");
    assert_eq!(
        std::fs::read(tmp.path().join("capturado.bin")).unwrap(),
        *data
    );
}
