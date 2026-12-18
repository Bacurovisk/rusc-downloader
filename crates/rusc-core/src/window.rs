//! Abre a janela (`rusc-ui`) ou traz para a frente a que já está aberta.

use rusc_ipc::Event;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tracing::{info, warn};

use crate::{Engine, server};

/// Uma janela recém-iniciada leva um instante para se conectar; nesse
/// intervalo um segundo clique não deve abrir outra.
const SPAWN_GRACE: Duration = Duration::from_secs(5);

static LAST_SPAWN: Mutex<Option<Instant>> = Mutex::new(None);

/// Mostra a janela: avisa a que já está conectada ou inicia uma nova.
pub fn open(engine: &Engine) {
    if server::ui_connected() {
        engine.notify(Event::ShowWindow);
        return;
    }
    let mut last = LAST_SPAWN.lock().unwrap_or_else(|e| e.into_inner());
    if last.is_some_and(|t| t.elapsed() < SPAWN_GRACE) {
        return;
    }
    match spawn_ui() {
        Ok(()) => {
            info!("janela iniciada");
            *last = Some(Instant::now());
        }
        Err(e) => warn!("não foi possível abrir a janela: {e}"),
    }
}

/// Inicia `rusc-ui` (na mesma pasta do núcleo).
fn spawn_ui() -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    let ui = exe.with_file_name(if cfg!(windows) {
        "rusc-ui.exe"
    } else {
        "rusc-ui"
    });
    std::process::Command::new(ui)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
}
