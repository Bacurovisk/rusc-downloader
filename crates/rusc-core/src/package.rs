//! O que só a cópia da Microsoft Store precisa: ela não tem instalador, então
//! é o núcleo que registra a captura e pede ao Windows para abrir no início.

use anyhow::{Context, Result, bail};
use rusc_core::Engine;
use tokio::sync::broadcast::error::RecvError;
use tracing::{info, warn};
use windows::ApplicationModel::Activation::ActivationKind;
use windows::ApplicationModel::{AppInstance, StartupTask, StartupTaskState};
use windows::core::h;

/// O Windows abriu o Rusc sozinho, no início da sessão?
pub fn started_with_windows() -> bool {
    AppInstance::GetActivatedEventArgs()
        .and_then(|args| args.Kind())
        .is_ok_and(|kind| kind == ActivationKind::StartupTask)
}

/// Mantém o registro nos navegadores igual à configuração. Refaz ao abrir,
/// porque a pasta do pacote muda a cada versão.
pub async fn keep_capture(engine: Engine) {
    let mut events = engine.subscribe();
    let mut current = None;
    loop {
        let on = engine.settings().browser_capture;
        if current != Some(on) {
            current = Some(on);
            match register_capture(on).await {
                Ok(()) => info!(
                    "captura pelo navegador: {}",
                    if on { "ligada" } else { "desligada" }
                ),
                Err(e) => warn!("não foi possível mudar a captura pelo navegador: {e:#}"),
            }
        }
        loop {
            match events.recv().await {
                Ok(rusc_ipc::Event::SettingsChanged { .. }) | Err(RecvError::Lagged(_)) => break,
                Ok(_) => {}
                Err(RecvError::Closed) => return,
            }
        }
    }
}

async fn register_capture(on: bool) -> Result<()> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let host = std::env::current_exe()?.with_file_name("rusc-host.exe");
    let out = tokio::process::Command::new(host)
        .arg(if on { "--install" } else { "--uninstall" })
        .stdin(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .await
        .context("rusc-host não iniciou")?;
    if !out.status.success() {
        bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(())
}

/// A tarefa de início declarada em `installer/msix/AppxManifest.xml`.
fn startup_task() -> Result<StartupTask> {
    Ok(StartupTask::GetAsync(h!("RuscDownloader"))?.join()?)
}

pub fn autostart_enabled() -> Result<bool> {
    Ok(is_on(startup_task()?.State()?))
}

pub fn set_autostart(enabled: bool) -> Result<()> {
    let task = startup_task()?;
    if !enabled {
        return Ok(task.Disable()?);
    }
    if !is_on(task.RequestEnableAsync()?.join()?) {
        // Quem desligou por lá precisa religar por lá: o Windows não deixa o programa mudar.
        bail!("desligado em Configurações do Windows > Aplicativos > Inicialização");
    }
    Ok(())
}

fn is_on(state: StartupTaskState) -> bool {
    state == StartupTaskState::Enabled || state == StartupTaskState::EnabledByPolicy
}
