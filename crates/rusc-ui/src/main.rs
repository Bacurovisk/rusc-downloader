//! Janela do Rusc Downloader. É apenas um cliente do núcleo: pode ser
//! fechada a qualquer momento sem afetar os downloads.
//!
//! Se o núcleo não estiver rodando, a janela o inicia em segundo plano
//! (`rusc-core.exe` na mesma pasta do executável).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

slint::include_modules!();

mod format;

use rusc_ipc::{
    AddDownload, DownloadId, DownloadInfo, DownloadStatus, Event, PROTOCOL_VERSION, Request,
    RequestEnvelope, ResponseData, ServerMessage, Settings, SettingsPatch, read_message, transport,
    write_message,
};
use slint::{Model, ModelRc, VecModel, Weak};
use std::rc::Rc;
use std::time::Duration;
use tokio::sync::mpsc;

/// Mudanças que a thread de IPC pede para a thread da interface aplicar.
enum UiUpdate {
    Replace(Vec<DownloadInfo>),
    Upsert(DownloadInfo),
    Remove(DownloadId),
    Settings(Settings),
    Status(String),
}

fn main() -> anyhow::Result<()> {
    let window = MainWindow::new()?;
    window.set_downloads(ModelRc::from(Rc::new(VecModel::<DownloadItem>::default())));

    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel::<Request>();

    {
        let tx = cmd_tx.clone();
        let weak = window.as_weak();
        window.on_add_url(move |url| {
            let url = url.trim().to_owned();
            if url.is_empty() {
                return;
            }
            let _ = tx.send(Request::Add(AddDownload {
                url,
                ..Default::default()
            }));
            if let Some(w) = weak.upgrade() {
                w.set_new_url("".into());
            }
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_pause(move |id| {
            let _ = tx.send(Request::Pause { id: id.into() });
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_resume(move |id| {
            let _ = tx.send(Request::Resume { id: id.into() });
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_remove(move |id| {
            let _ = tx.send(Request::Remove {
                id: id.into(),
                delete_file: false,
            });
        });
    }
    {
        let tx = cmd_tx.clone();
        let weak = window.as_weak();
        window.on_refresh_url(move |id, url| {
            let url = url.trim().to_owned();
            let Some(w) = weak.upgrade() else { return };
            if url.is_empty() {
                w.set_status_text(
                    "Cole o novo link no campo de cima e clique em \"Atualizar link\"".into(),
                );
                return;
            }
            w.set_new_url("".into());
            w.set_status_text("Verificando o novo link...".into());
            let _ = tx.send(Request::RefreshUrl { id: id.into(), url });
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_apply_speed_limit(move |kib| {
            let _ = tx.send(Request::SetSettings(SettingsPatch {
                speed_limit: Some(u64::try_from(kib).unwrap_or(0) * 1024),
                ..Default::default()
            }));
        });
    }
    drop(cmd_tx);

    let weak = window.as_weak();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime tokio");
        rt.block_on(ipc_loop(weak, cmd_rx));
    });

    window.run()?;
    Ok(())
}

/// Aplica uma atualização na thread da interface.
fn apply(weak: &Weak<MainWindow>, update: UiUpdate) {
    let weak = weak.clone();
    let _ = slint::invoke_from_event_loop(move || {
        let Some(w) = weak.upgrade() else { return };
        let model = w.get_downloads();
        let Some(rows) = model.as_any().downcast_ref::<VecModel<DownloadItem>>() else {
            return;
        };
        let position = |id: DownloadId| rows.iter().position(|r| i64::from(r.id) == id);
        match update {
            UiUpdate::Replace(list) => {
                rows.set_vec(list.iter().map(to_item).collect::<Vec<_>>());
            }
            UiUpdate::Upsert(info) => match position(info.id) {
                Some(i) => rows.set_row_data(i, to_item(&info)),
                None => rows.push(to_item(&info)),
            },
            UiUpdate::Remove(id) => {
                if let Some(i) = position(id) {
                    rows.remove(i);
                }
            }
            UiUpdate::Settings(s) => {
                w.set_speed_limit_kib(i32::try_from(s.speed_limit / 1024).unwrap_or(i32::MAX));
            }
            UiUpdate::Status(text) => w.set_status_text(text.into()),
        }
    });
}

fn to_item(d: &DownloadInfo) -> DownloadItem {
    DownloadItem {
        id: i32::try_from(d.id).unwrap_or(i32::MAX),
        name: if d.file_name.is_empty() {
            d.url.clone().into()
        } else {
            d.file_name.clone().into()
        },
        detail: format::detail(d).into(),
        progress: match d.total_size {
            Some(t) if t > 0 => (d.downloaded as f64 / t as f64) as f32,
            _ => 0.0,
        },
        can_pause: matches!(
            d.status,
            DownloadStatus::Queued | DownloadStatus::Downloading
        ),
        can_resume: d.status.is_resumable_by_user(),
        failed: d.status == DownloadStatus::Failed,
    }
}

/// Conecta ao núcleo (iniciando-o se preciso), mantém a lista sincronizada
/// e envia os comandos da janela. Reconecta sozinho se a conexão cair.
async fn ipc_loop(weak: Weak<MainWindow>, mut commands: mpsc::UnboundedReceiver<Request>) {
    let mut tried_spawn = false;
    let mut next_id: u64 = 1;
    loop {
        let stream = match transport::connect().await {
            Ok(s) => s,
            Err(_) => {
                if !tried_spawn {
                    tried_spawn = true;
                    let msg = match spawn_core() {
                        Ok(()) => "Iniciando o núcleo...".to_owned(),
                        Err(e) => format!("Não foi possível iniciar o núcleo: {e}"),
                    };
                    apply(&weak, UiUpdate::Status(msg));
                } else {
                    apply(
                        &weak,
                        UiUpdate::Status("Sem conexão com o núcleo; tentando de novo...".into()),
                    );
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
                continue;
            }
        };
        apply(&weak, UiUpdate::Status("Conectado".into()));

        let (mut reader, mut writer) = tokio::io::split(stream);
        // Leitura numa tarefa própria: `read_message` não pode ser
        // interrompida no meio de uma mensagem.
        let (msg_tx, mut msg_rx) = mpsc::unbounded_channel::<ServerMessage>();
        let reader_task = tokio::spawn(async move {
            while let Ok(Some(m)) = read_message::<_, ServerMessage>(&mut reader).await {
                if msg_tx.send(m).is_err() {
                    break;
                }
            }
        });

        let hello = [
            Request::Hello {
                client: "rusc-ui".into(),
                protocol: PROTOCOL_VERSION,
            },
            Request::List,
            Request::GetSettings,
        ];
        let mut ok = true;
        for request in hello {
            let env = RequestEnvelope {
                id: next_id,
                request,
            };
            next_id += 1;
            if write_message(&mut writer, &env).await.is_err() {
                ok = false;
                break;
            }
        }

        if ok {
            loop {
                tokio::select! {
                    cmd = commands.recv() => {
                        let Some(request) = cmd else {
                            // Janela fechada.
                            reader_task.abort();
                            return;
                        };
                        let env = RequestEnvelope { id: next_id, request };
                        next_id += 1;
                        if write_message(&mut writer, &env).await.is_err() {
                            break;
                        }
                    }
                    msg = msg_rx.recv() => match msg {
                        Some(m) => handle_message(&weak, m),
                        None => break,
                    },
                }
            }
        }
        reader_task.abort();
        apply(
            &weak,
            UiUpdate::Status("Conexão com o núcleo perdida; reconectando...".into()),
        );
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

fn handle_message(weak: &Weak<MainWindow>, msg: ServerMessage) {
    match msg {
        ServerMessage::Response { error: Some(e), .. } => {
            apply(weak, UiUpdate::Status(format!("Erro: {e}")))
        }
        ServerMessage::Response { data: Some(d), .. } => match d {
            ResponseData::Downloads(list) => apply(weak, UiUpdate::Replace(list)),
            ResponseData::Download(info) => apply(weak, UiUpdate::Upsert(info)),
            ResponseData::Settings(s) => apply(weak, UiUpdate::Settings(s)),
            ResponseData::Hello { .. } | ResponseData::Ok => {}
        },
        ServerMessage::Response { .. } => {}
        ServerMessage::Event { event } => match event {
            Event::DownloadAdded { download } | Event::DownloadUpdated { download } => {
                apply(weak, UiUpdate::Upsert(download));
            }
            Event::DownloadRemoved { id } => apply(weak, UiUpdate::Remove(id)),
            Event::SettingsChanged { settings } => apply(weak, UiUpdate::Settings(settings)),
        },
    }
}

/// Inicia o núcleo em segundo plano, sem janela de console.
fn spawn_core() -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    let core = exe.with_file_name(if cfg!(windows) {
        "rusc-core.exe"
    } else {
        "rusc-core"
    });
    let mut cmd = std::process::Command::new(core);
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn().map(|_| ())
}
