//! Testes de ponta a ponta com um servidor HTTP mínimo local.

use rusc_core::{Engine, Store, http};
use rusc_ipc::{
    AddDownload, DownloadId, DownloadInfo, DownloadStatus, Event, FileKind, FinishAction,
    MAIN_QUEUE, MoveTo, QueueConfig, QueueId, Rule, ScanState, Schedule, Settings, SettingsPatch,
    VideoQuality, days,
};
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
        max_total: 0,
        clipboard_monitor: true,
        video_quality: VideoQuality::P1080,
        defender_scan: false,
        update_check: false,
        browser_capture: true,
        language: String::new(),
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

fn add_to(e: &Engine, url: String, queue_id: QueueId) -> DownloadId {
    e.add(AddDownload {
        url,
        queue_id: Some(queue_id),
        ..Default::default()
    })
    .unwrap()
    .id
}

fn status(e: &Engine, id: DownloadId) -> DownloadStatus {
    e.get(id).unwrap().status
}

fn slow(e: &Engine, max_main: u32) {
    e.set_settings(SettingsPatch {
        speed_limit: Some(256 * 1024),
        max_concurrent: Some(max_main),
        ..Default::default()
    })
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn each_queue_has_its_own_limit() {
    let tmp = tempfile::tempdir().unwrap();
    let base = serve(test_data(), true).await;
    let e = engine(&tmp.path().join("db.sqlite"), tmp.path());
    slow(&e, 1);
    let other = e
        .add_queue(QueueConfig {
            name: "Outra".into(),
            max_concurrent: 2,
            schedule: Schedule::default(),
            on_finish: FinishAction::Nothing,
        })
        .await
        .unwrap();
    assert!(other.open);
    let main: Vec<_> = (0..3).map(|i| add(&e, format!("{base}/m{i}"))).collect();
    let second: Vec<_> = (0..3)
        .map(|i| add_to(&e, format!("{base}/o{i}"), other.id))
        .collect();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let running = |ids: &[DownloadId]| {
        ids.iter()
            .filter(|&&id| status(&e, id) == DownloadStatus::Downloading)
            .count()
    };
    assert_eq!(running(&main), 1);
    assert_eq!(running(&second), 2);
    assert_eq!(e.queues().unwrap().len(), 2);
    assert!(
        e.add_queue(QueueConfig {
            name: " outra ".into(),
            max_concurrent: 1,
            schedule: Schedule::default(),
            on_finish: FinishAction::Nothing,
        })
        .await
        .is_err(),
        "nome repetido"
    );
    assert!(
        e.add(AddDownload {
            url: format!("{base}/x"),
            queue_id: Some(999),
            ..Default::default()
        })
        .is_err(),
        "fila inexistente"
    );

    // Excluir a fila manda os downloads dela para a Principal.
    e.remove_queue(other.id).await.unwrap();
    for &id in &second {
        assert_eq!(e.get(id).unwrap().queue_id, MAIN_QUEUE);
    }
    assert!(e.remove_queue(MAIN_QUEUE).await.is_err());
    e.pause_all().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn reorder_changes_who_starts_next() {
    let tmp = tempfile::tempdir().unwrap();
    let base = serve(test_data(), true).await;
    let e = engine(&tmp.path().join("db.sqlite"), tmp.path());
    slow(&e, 1);
    let ids: Vec<_> = (0..3).map(|i| add(&e, format!("{base}/{i}"))).collect();
    wait_for(&e, ids[0], "início", |i| {
        i.status == DownloadStatus::Downloading
    })
    .await;
    e.reorder(ids[2], MoveTo::Top).unwrap();
    e.pause(ids[0]).await.unwrap();
    wait_for(&e, ids[2], "início do reordenado", |i| {
        i.status == DownloadStatus::Downloading
    })
    .await;
    assert_eq!(status(&e, ids[1]), DownloadStatus::Queued);
    e.pause_all().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn scheduled_queue_waits_for_its_window() {
    let tmp = tempfile::tempdir().unwrap();
    let base = serve(test_data(), true).await;
    let e = engine(&tmp.path().join("db.sqlite"), tmp.path());
    slow(&e, 3);
    // Segunda-feira, 00:30.
    let now = Arc::new(std::sync::Mutex::new((0u8, 30u16, 0u8)));
    {
        let now = now.clone();
        e.set_clock(Arc::new(move || *now.lock().unwrap()));
    }
    let set_time = |day: u8, minute: u16| *now.lock().unwrap() = (day, minute, 0);

    let night = e
        .add_queue(QueueConfig {
            name: "Noite".into(),
            max_concurrent: 2,
            schedule: Schedule {
                enabled: true,
                start: 60,
                stop: 7 * 60,
                days: days::ALL,
            },
            on_finish: FinishAction::Nothing,
        })
        .await
        .unwrap();
    assert!(!night.open, "fora do horário");
    let id = add_to(&e, format!("{base}/noite"), night.id);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(status(&e, id), DownloadStatus::Queued, "espera o horário");

    // "Iniciar agora" abre fora do horário.
    let forced = e.start_queue_now(night.id).unwrap();
    assert!(forced.open && forced.forced);
    wait_for(&e, id, "início forçado", |i| {
        i.status == DownloadStatus::Downloading
    })
    .await;

    // Entrou no horário: continua baixando, agora pelo horário.
    set_time(0, 90);
    e.check_schedules().await;
    let q = e.queue(night.id).unwrap();
    assert!(q.open && !q.forced);
    assert_eq!(status(&e, id), DownloadStatus::Downloading);

    // Saiu do horário: volta para a fila (não fica pausado) e guarda o progresso.
    wait_for(&e, id, "progresso", |i| i.downloaded > 0).await;
    set_time(0, 7 * 60 + 5);
    e.check_schedules().await;
    assert!(!e.queue(night.id).unwrap().open);
    let info = wait_for(&e, id, "volta à fila", |i| {
        i.status == DownloadStatus::Queued
    })
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        status(&e, id),
        DownloadStatus::Queued,
        "não recomeça fora do horário"
    );
    assert!(info.downloaded > 0);

    // Mudar o horário para incluir agora abre a fila na hora.
    e.update_queue(
        night.id,
        QueueConfig {
            name: "Noite".into(),
            max_concurrent: 2,
            schedule: Schedule {
                enabled: true,
                start: 7 * 60,
                stop: 8 * 60,
                days: days::MONDAY,
            },
            on_finish: FinishAction::Nothing,
        },
    )
    .await
    .unwrap();
    wait_for(&e, id, "início no novo horário", |i| {
        i.status == DownloadStatus::Downloading
    })
    .await;

    // Mover para a Principal (sem agendamento) também funciona fora do horário.
    set_time(1, 12 * 60);
    e.check_schedules().await;
    wait_for(&e, id, "parada", |i| i.status == DownloadStatus::Queued).await;
    e.move_to_queue(id, MAIN_QUEUE).await.unwrap();
    wait_for(&e, id, "início na Principal", |i| {
        i.status == DownloadStatus::Downloading
    })
    .await;
    e.pause_all().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn scheduler_sleeps_until_next_boundary() {
    let tmp = tempfile::tempdir().unwrap();
    let e = engine(&tmp.path().join("db.sqlite"), tmp.path());
    // Segunda, 00:58:50.
    e.set_clock(Arc::new(|| (0, 58, 50)));
    // Sem fila agendada: só a espera máxima (5 min).
    assert!(e.schedule_wait() > Duration::from_secs(299));
    e.add_queue(QueueConfig {
        name: "Noite".into(),
        max_concurrent: 1,
        schedule: Schedule {
            enabled: true,
            start: 60,
            stop: 7 * 60,
            days: days::ALL,
        },
        on_finish: FinishAction::Nothing,
    })
    .await
    .unwrap();
    // 01:00 chega em 70 s (mais a folga).
    let wait = e.schedule_wait();
    assert!(
        wait >= Duration::from_secs(70) && wait < Duration::from_secs(71),
        "{wait:?}"
    );
}

/// Com o relógio real: a fila abre no minuto exato, sem esperar uma checagem periódica.
#[tokio::test(flavor = "multi_thread")]
async fn scheduler_wakes_on_the_boundary() {
    let tmp = tempfile::tempdir().unwrap();
    let base = serve(test_data(), true).await;
    let e = engine(&tmp.path().join("db.sqlite"), tmp.path());
    slow(&e, 1);
    // Relógio falso que avança junto com o tempo real, começando em 00:59:58.
    let t0 = std::time::Instant::now();
    e.set_clock(Arc::new(move || {
        let s = 59 * 60 + 58 + t0.elapsed().as_secs();
        (0, (s / 60) as u16, (s % 60) as u8)
    }));
    let q = e
        .add_queue(QueueConfig {
            name: "Uma hora".into(),
            max_concurrent: 1,
            schedule: Schedule {
                enabled: true,
                start: 60,
                stop: 2 * 60,
                days: days::ALL,
            },
            on_finish: FinishAction::Nothing,
        })
        .await
        .unwrap();
    assert!(!q.open);
    let id = add_to(&e, format!("{base}/agendado"), q.id);
    tokio::time::sleep(Duration::from_millis(1000)).await;
    assert_eq!(
        status(&e, id),
        DownloadStatus::Queued,
        "00:59:59: ainda não"
    );
    // 01:00 chega ~2 s depois do início; o agendador acorda nessa hora.
    tokio::time::sleep(Duration::from_millis(1700)).await;
    assert_ne!(
        status(&e, id),
        DownloadStatus::Queued,
        "começou às 01:00 sem atraso"
    );
    e.pause_all().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn total_limit_across_queues() {
    let tmp = tempfile::tempdir().unwrap();
    let base = serve(test_data(), true).await;
    let e = engine(&tmp.path().join("db.sqlite"), tmp.path());
    slow(&e, 3);
    let s = e
        .set_settings(SettingsPatch {
            max_total: Some(3),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(s.max_total, 3);
    let other = e
        .add_queue(QueueConfig {
            name: "Outra".into(),
            max_concurrent: 3,
            schedule: Schedule::default(),
            on_finish: FinishAction::Nothing,
        })
        .await
        .unwrap();
    // Ordem: 2 na Principal, 2 na Outra, 1 na Principal. Cabem 3 no total.
    let ids = [
        add(&e, format!("{base}/a")),
        add(&e, format!("{base}/b")),
        add_to(&e, format!("{base}/c"), other.id),
        add_to(&e, format!("{base}/d"), other.id),
        add(&e, format!("{base}/e")),
    ];
    tokio::time::sleep(Duration::from_millis(300)).await;
    let st: Vec<_> = ids.iter().map(|&id| status(&e, id)).collect();
    use DownloadStatus::{Downloading as D, Queued as Q};
    assert_eq!(st, [D, D, D, Q, Q], "os primeiros da lista entram");

    // Liberar o limite total deixa cada fila usar o seu.
    e.set_settings(SettingsPatch {
        max_total: Some(0),
        ..Default::default()
    })
    .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(ids.iter().all(|&id| status(&e, id) == D));
    e.pause_all().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn clipboard_offers_each_file_link_once() {
    let tmp = tempfile::tempdir().unwrap();
    let e = engine(&tmp.path().join("db"), tmp.path());
    // Sem janela conectada a oferta fica guardada para a que vai abrir.
    let o = e.offer_clipboard(" https://ex.com/a/setup.exe\n").unwrap();
    assert_eq!(o.file_name, "setup.exe");
    assert_eq!(
        e.take_pending_offer(),
        Some(Event::ClipboardOffer {
            url: "https://ex.com/a/setup.exe".into(),
            file_name: "setup.exe".into(),
            video: false,
        })
    );
    assert_eq!(e.take_pending_offer(), None, "entregue uma vez só");
    // O mesmo link de novo, texto comum e página: nada.
    assert!(e.offer_clipboard("https://ex.com/a/setup.exe").is_none());
    assert!(e.offer_clipboard("olá").is_none());
    assert!(e.offer_clipboard("https://ex.com/").is_none());
    // Link que já está na lista (pausado para não baixar de verdade).
    e.add(AddDownload {
        url: "https://ex.com/b.zip".into(),
        start_paused: true,
        ..Default::default()
    })
    .unwrap();
    assert!(e.offer_clipboard("https://ex.com/b.zip").is_none());
    // Desligado nas configurações.
    e.set_settings(SettingsPatch {
        clipboard_monitor: Some(false),
        ..Default::default()
    })
    .unwrap();
    assert!(e.offer_clipboard("https://ex.com/c.iso").is_none());
    assert!(!e.settings().clipboard_monitor);
    e.set_settings(SettingsPatch {
        clipboard_monitor: Some(true),
        ..Default::default()
    })
    .unwrap();
    assert!(e.offer_clipboard("https://ex.com/c.iso").is_some());
}

/// O `MpCmdRun.exe` de mentira, compilado junto com os testes.
fn fake_defender() -> std::path::PathBuf {
    let me = std::env::current_exe().unwrap();
    let dir = me.parent().and_then(Path::parent).unwrap().join("examples");
    let path = dir.join(format!("fake-mpcmdrun{}", std::env::consts::EXE_SUFFIX));
    assert!(path.is_file(), "rode `cargo test` sem filtrar por --test");
    path
}

#[tokio::test(flavor = "multi_thread")]
async fn scans_finished_downloads() {
    let tmp = tempfile::tempdir().unwrap();
    let e = engine(&tmp.path().join("rusc.db"), tmp.path());
    e.set_defender(fake_defender());
    let base = serve(test_data(), true).await;
    let add_named = |name: &str| {
        e.add(AddDownload {
            url: format!("{base}/x"),
            file_name: Some(name.into()),
            ..Default::default()
        })
        .unwrap()
        .id
    };

    // Desligado por padrão; o pedido avulso funciona mesmo assim.
    let id = add_named("limpo.bin");
    let info = wait_for(&e, id, "conclusão", |d| {
        d.status == DownloadStatus::Completed
    })
    .await;
    assert_eq!(info.scan, None);
    assert_eq!(e.scan(id).unwrap().scan, Some(ScanState::Scanning));
    wait_for(&e, id, "limpo", |d| d.scan == Some(ScanState::Clean)).await;

    // Ligado: verifica sozinho, um de cada vez.
    e.set_settings(SettingsPatch {
        defender_scan: Some(true),
        ..Default::default()
    })
    .unwrap();
    let virus = add_named("virus.bin");
    let gone = add_named("quarentena.bin");
    let info = wait_for(&e, virus, "ameaça", |d| {
        matches!(d.scan, Some(ScanState::Threat { .. }))
    })
    .await;
    assert_eq!(info.status, DownloadStatus::Completed);
    assert_eq!(
        info.scan,
        Some(ScanState::Threat {
            name: Some("Virus:DOS/EICAR_Test_File".into())
        })
    );
    assert!(tmp.path().join("virus.bin").exists(), "nada é apagado");
    wait_for(&e, gone, "removido", |d| d.scan == Some(ScanState::Removed)).await;

    // Arquivo apagado pelo usuário e download ainda não concluído.
    std::fs::remove_file(tmp.path().join("limpo.bin")).unwrap();
    e.scan(id).unwrap();
    wait_for(&e, id, "falha", |d| {
        matches!(d.scan, Some(ScanState::Failed { .. }))
    })
    .await;
    let paused = e
        .add(AddDownload {
            url: format!("{base}/y"),
            start_paused: true,
            ..Default::default()
        })
        .unwrap();
    assert!(e.scan(paused.id).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn interrupted_scan_restarts() {
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("rusc.db");
    let base = serve(test_data(), true).await;
    let id = {
        let e = engine(&db, tmp.path());
        e.set_defender(fake_defender());
        let id = add(&e, format!("{base}/x"));
        wait_for(&e, id, "conclusão", |d| {
            d.status == DownloadStatus::Completed
        })
        .await;
        e.scan(id).unwrap();
        e.shutdown().await;
        assert_eq!(e.get(id).unwrap().scan, Some(ScanState::Scanning));
        id
    };
    let e = Engine::new(
        Store::open(&db).unwrap(),
        http::build_client().unwrap(),
        settings(tmp.path()),
    )
    .unwrap();
    e.set_defender(fake_defender());
    e.start().unwrap();
    wait_for(&e, id, "limpo", |d| d.scan == Some(ScanState::Clean)).await;
}

type Actions = Arc<std::sync::Mutex<Vec<FinishAction>>>;

/// Troca a ação real por um registro do que seria feito.
fn record_power(e: &Engine, seconds: u32) -> Actions {
    let done = Actions::default();
    let log = done.clone();
    e.set_finish_countdown(seconds);
    e.set_power(move |a| {
        log.lock().unwrap().push(a);
        Ok(())
    });
    done
}

async fn on_finish(e: &Engine, id: QueueId, action: FinishAction) {
    let q = e.queue(id).unwrap();
    let config = QueueConfig {
        name: q.name,
        max_concurrent: q.max_concurrent,
        schedule: q.schedule,
        on_finish: action,
    };
    e.update_queue(id, config).await.unwrap();
}

async fn until(what: &str, pred: impl Fn() -> bool) {
    for _ in 0..200 {
        if pred() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("tempo esgotado esperando {what}");
}

fn counting(e: &Engine) -> bool {
    e.finish_info().countdown.is_some()
}

#[tokio::test]
async fn finish_action_waits_for_every_queue() {
    let base = serve(test_data(), true).await;
    let dir = tempfile::tempdir().unwrap();
    let e = engine(&dir.path().join("r.db"), dir.path());
    let done = record_power(&e, 1);
    on_finish(&e, MAIN_QUEUE, FinishAction::Shutdown).await;
    assert!(!counting(&e), "fila que não baixou nada não terminou");

    // Outra fila, sem ação, ainda está baixando devagar.
    let other = QueueConfig {
        name: "Outra".into(),
        max_concurrent: 1,
        schedule: Schedule::default(),
        on_finish: FinishAction::Nothing,
    };
    let other = e.add_queue(other).await.unwrap().id;
    let quick = add(&e, format!("{base}/a"));
    wait_for(&e, quick, "concluir", |d| {
        d.status == DownloadStatus::Completed
    })
    .await;
    until("contagem", || counting(&e)).await;
    slow(&e, 3);
    let long = add_to(&e, format!("{base}/b"), other);
    assert!(!counting(&e), "um download novo interrompe a contagem");
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(status(&e, long), DownloadStatus::Downloading);
    assert!(done.lock().unwrap().is_empty(), "esperou a outra fila");

    e.set_settings(SettingsPatch {
        speed_limit: Some(0),
        ..Default::default()
    })
    .unwrap();
    until("ação", || !done.lock().unwrap().is_empty()).await;
    assert_eq!(*done.lock().unwrap(), [FinishAction::Shutdown]);
    assert_eq!(status(&e, long), DownloadStatus::Completed);
    assert!(!counting(&e));
    // Uma vez só: fila parada não desliga de novo.
    e.check_schedules().await;
    assert!(!counting(&e));
}

#[tokio::test]
async fn finish_action_can_be_cancelled() {
    let base = serve(test_data(), true).await;
    let dir = tempfile::tempdir().unwrap();
    let e = engine(&dir.path().join("r.db"), dir.path());
    let done = record_power(&e, 60);
    on_finish(&e, MAIN_QUEUE, FinishAction::Sleep).await;

    add(&e, format!("{base}/a"));
    until("contagem", || counting(&e)).await;
    let c = e.finish_info().countdown.unwrap();
    assert_eq!((c.queue_id, c.action), (MAIN_QUEUE, FinishAction::Sleep));
    until("segundos passarem", || {
        e.finish_info().countdown.is_some_and(|c| c.seconds < 60)
    })
    .await;
    assert_eq!(e.cancel_finish().countdown, None);
    e.check_schedules().await;
    assert!(!counting(&e), "cancelada não volta sozinha");

    // Vale de novo no próximo download; mudar para "nada" também cancela.
    add(&e, format!("{base}/b"));
    until("segunda contagem", || counting(&e)).await;
    on_finish(&e, MAIN_QUEUE, FinishAction::Hibernate).await;
    let c = e.finish_info().countdown.unwrap();
    assert_eq!(c.action, FinishAction::Hibernate);
    on_finish(&e, MAIN_QUEUE, FinishAction::Nothing).await;
    assert!(!counting(&e));
    assert!(done.lock().unwrap().is_empty());
}

#[tokio::test]
async fn finish_action_ignores_failures_and_pauses() {
    let base = serve(test_data(), true).await;
    let dir = tempfile::tempdir().unwrap();
    let e = engine(&dir.path().join("r.db"), dir.path());
    record_power(&e, 60);
    on_finish(&e, MAIN_QUEUE, FinishAction::Shutdown).await;

    // Só falhas: nada foi baixado.
    let bad = add(&e, format!("{base}/missing"));
    wait_for(&e, bad, "falhar", |d| d.status == DownloadStatus::Failed).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!counting(&e));

    // Um conclui, entra outro e o usuário o pausa: ele está no PC.
    add(&e, format!("{base}/a"));
    until("contagem", || counting(&e)).await;
    slow(&e, 1);
    let second = add(&e, format!("{base}/b"));
    assert!(!counting(&e));
    e.pause(second).await.unwrap();
    assert!(!counting(&e));
    e.set_settings(SettingsPatch {
        speed_limit: Some(0),
        ..Default::default()
    })
    .unwrap();
    e.resume(second).unwrap();
    until("segunda contagem", || counting(&e)).await;
}

#[tokio::test]
async fn finish_action_reports_errors() {
    let base = serve(test_data(), true).await;
    let dir = tempfile::tempdir().unwrap();
    let e = engine(&dir.path().join("r.db"), dir.path());
    e.set_finish_countdown(1);
    e.set_power(|_| anyhow::bail!("sem permissão"));
    on_finish(&e, MAIN_QUEUE, FinishAction::Hibernate).await;
    add(&e, format!("{base}/a"));
    until("erro", || e.finish_info().error.is_some()).await;
    let (action, reason) = e.finish_info().error.unwrap();
    assert_eq!(action, FinishAction::Hibernate);
    assert!(reason.contains("sem permissão"));
    assert_eq!(e.cancel_finish().error, None);
}

fn rule(kind: FileKind, folder: &str, queue_id: Option<QueueId>) -> Rule {
    Rule {
        enabled: true,
        kind,
        extensions: Vec::new(),
        site: String::new(),
        folder: folder.into(),
        queue_id,
    }
}

fn paused(url: String) -> AddDownload {
    AddDownload {
        url,
        start_paused: true,
        ..Default::default()
    }
}

/// O link não diz o tipo: só depois de o servidor dar o nome ("teste.bin") a
/// regra escolhe a subpasta e a fila, e o download espera a vez na fila nova.
#[tokio::test(flavor = "multi_thread")]
async fn rules_decide_after_the_server_names_the_file() {
    let tmp = tempfile::tempdir().unwrap();
    let data = test_data();
    let base = serve(data.clone(), true).await;
    let e = engine(&tmp.path().join("t.db"), tmp.path());
    e.set_clock(Arc::new(|| (0, 12 * 60, 0)));
    let night = e
        .add_queue(QueueConfig {
            name: "Noite".into(),
            max_concurrent: 1,
            schedule: Schedule {
                enabled: true,
                start: 60,
                stop: 120,
                days: days::ALL,
            },
            on_finish: FinishAction::Nothing,
        })
        .await
        .unwrap()
        .id;
    e.set_rules(vec![
        rule(FileKind::Archive, "Compactados", None),
        rule(FileKind::DiskImage, "Imagens/Discos", Some(night)),
    ])
    .unwrap();

    let id = add(&e, format!("{base}/baixar?id=1"));
    assert_eq!(e.get(id).unwrap().queue_id, MAIN_QUEUE);
    let info = wait_for(&e, id, "a fila da regra", |d| d.queue_id == night).await;
    assert_eq!(info.status, DownloadStatus::Queued);
    let dir = tmp.path().join("Imagens").join("Discos");
    assert_eq!(Path::new(&info.dir), dir);

    e.start_queue_now(night).unwrap();
    wait_for(&e, id, "concluir", |d| {
        d.status == DownloadStatus::Completed
    })
    .await;
    assert!(std::fs::read(dir.join("teste.bin")).unwrap() == *data);
    assert!(!tmp.path().join("teste.bin").exists());
    e.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn rules_respect_what_was_chosen() {
    let tmp = tempfile::tempdir().unwrap();
    let base = serve(test_data(), true).await;
    let db = tmp.path().join("t.db");
    let e = engine(&db, tmp.path());
    let queue = |name: &str| QueueConfig {
        name: name.into(),
        max_concurrent: 1,
        schedule: Schedule::default(),
        on_finish: FinishAction::Nothing,
    };
    let isos = e.add_queue(queue("ISOs")).await.unwrap().id;
    let other = e.add_queue(queue("Outra")).await.unwrap().id;
    e.set_rules(vec![rule(FileKind::DiskImage, "ISOs", Some(isos))])
        .unwrap();

    // Nome já conhecido (navegador): decide ao adicionar.
    let mut named = paused(format!("{base}/x"));
    named.file_name = Some("a.iso".into());
    let d = e.add(named.clone()).unwrap();
    assert_eq!(
        (d.queue_id, Path::new(&d.dir)),
        (isos, &*tmp.path().join("ISOs"))
    );
    // Pasta e fila do pedido valem mais que as da regra.
    let chosen = tmp.path().join("escolhida").to_string_lossy().into_owned();
    named.dir = Some(chosen.clone());
    named.queue_id = Some(other);
    let d = e.add(named).unwrap();
    assert_eq!((d.queue_id, d.dir), (other, chosen));

    // Palpite pelo link; mudar a fila à mão antes de começar também vale mais.
    let d = e.add(paused(format!("{base}/b.iso"))).unwrap();
    assert_eq!(d.queue_id, isos);
    e.move_to_queue(d.id, other).await.unwrap();
    e.resume(d.id).unwrap();
    let d = wait_for(&e, d.id, "concluir", |d| {
        d.status == DownloadStatus::Completed
    })
    .await;
    assert_eq!(d.queue_id, other);
    assert!(tmp.path().join("ISOs").join("teste.bin").exists());

    // Fila excluída: a regra passa a usar a Principal, e isso fica salvo.
    e.remove_queue(isos).await.unwrap();
    assert_eq!(e.rules()[0].queue_id, Some(MAIN_QUEUE));
    assert!(
        e.set_rules(vec![rule(FileKind::Any, "../x", None)])
            .is_err()
    );
    assert_eq!(Store::open(&db).unwrap().rules().unwrap(), e.rules());
    e.shutdown().await;
}
