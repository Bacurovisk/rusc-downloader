//! O que só a cópia da Microsoft Store precisa: o link `rusc://` que conecta
//! um navegador e o início com o Windows, que ela pede de outro jeito.
#![allow(unsafe_code)]

use crate::autostart;
use anyhow::{Result, bail};
use rusc_core::Engine;
use rusc_core::local::Pairing;
use rusc_i18n::t;
use std::sync::atomic::{AtomicBool, Ordering};
use tracing::{info, warn};
use windows::ApplicationModel::Activation::{ActivationKind, ProtocolActivatedEventArgs};
use windows::ApplicationModel::{AppInstance, StartupTask, StartupTaskState};
use windows::core::{Interface, h};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_DEFBUTTON2, MB_ICONQUESTION, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO,
    MESSAGEBOX_STYLE, MessageBoxW,
};

/// O Windows abriu o Rusc sozinho, no início da sessão?
pub fn started_with_windows() -> bool {
    AppInstance::GetActivatedEventArgs()
        .and_then(|args| args.Kind())
        .is_ok_and(|kind| kind == ActivationKind::StartupTask)
}

/// O pedido de conexão, se o Rusc foi aberto por um link `rusc://pair`.
pub fn pairing() -> Option<Pairing> {
    let link = AppInstance::GetActivatedEventArgs()
        .and_then(|args| args.cast::<ProtocolActivatedEventArgs>())
        .and_then(|args| args.Uri()?.RawUri())
        .map(|uri| uri.to_string())
        // O Windows também passa o link na linha de comando.
        .or_else(|_| std::env::args().nth(1).ok_or(()))
        .ok()?;
    Pairing::from_link(&link)
}

/// Pergunta ao usuário, numa thread própria, se o navegador pode se conectar.
/// Se ele já está conectado, só abre a janela.
pub fn ask_pairing(engine: Engine, pairing: Pairing) {
    /// Uma pergunta por vez: qualquer site pode abrir um link `rusc://`.
    static ASKING: AtomicBool = AtomicBool::new(false);
    if ASKING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        if let Err(e) = answer_pairing(&engine, &pairing) {
            warn!("não foi possível conectar o navegador: {e:#}");
        }
        ASKING.store(false, Ordering::SeqCst);
    });
}

fn answer_pairing(engine: &Engine, pairing: &Pairing) -> Result<()> {
    if engine.is_paired(pairing)? {
        rusc_core::window::open(engine);
        return Ok(());
    }
    let browser = match pairing.browser() {
        "" => t!("navegador"),
        name => name.to_owned(),
    };
    let question = t!(
        "Conectar a extensão do Rusc no {browser}?\n\nEla poderá mandar downloads para o Rusc. Só aceite se você acabou de clicar em \"Conectar\" na extensão.",
        browser
    );
    // "Não" é o padrão: a pergunta pode aparecer enquanto se digita algo.
    if !ask(&question, MB_DEFBUTTON2) {
        info!("conexão recusada pelo usuário");
        return Ok(());
    }
    if !autostart::is_enabled()
        && ask(
            &t!(
                "Iniciar o Rusc com o Windows, só com o ícone na bandeja?\n\nCom o Rusc fechado, os downloads ficam com o navegador."
            ),
            0,
        )
        && let Err(e) = autostart::set_enabled(true)
    {
        warn!("início com o Windows: {e:#}");
    }
    engine.pair(pairing)?;
    info!("navegador conectado: {browser}");
    Ok(())
}

fn ask(text: &str, style: MESSAGEBOX_STYLE) -> bool {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (text, title) = (wide(text), wide("Rusc Downloader"));
    // SAFETY: os dois textos terminam em zero e vivem até a função voltar.
    let answer = unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_YESNO | MB_ICONQUESTION | MB_TOPMOST | MB_SETFOREGROUND | style,
        )
    };
    answer == IDYES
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
