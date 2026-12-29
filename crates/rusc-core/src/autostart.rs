//! "Iniciar com o Windows": um valor em
//! `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` apontando para este
//! executável. Vale só para o usuário atual e não precisa de administrador.
//! Desligado por padrão: nada é gravado até o usuário marcar a opção.
//!
//! Na cópia da Microsoft Store essa chave não funciona (o Windows a guarda
//! numa área só do pacote); lá vale a tarefa de início do próprio pacote.

use crate::package;
use anyhow::{Context, Result};
use rusc_ipc::app;
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "Rusc Downloader";

/// Linha de comando gravada no registro (caminho entre aspas).
fn command() -> Result<String> {
    let exe = std::env::current_exe().context("caminho do executável")?;
    Ok(format!("\"{}\"", exe.display()))
}

/// Está ligado *para este executável*? Se o programa mudou de pasta, o
/// valor antigo não conta (e será sobrescrito ao marcar de novo).
pub fn is_enabled() -> bool {
    if app::is_packaged() {
        return package::autostart_enabled().unwrap_or_else(|e| {
            tracing::warn!("início com o Windows: {e:#}");
            false
        });
    }
    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN_KEY, KEY_READ)
    else {
        return false;
    };
    match (key.get_value::<String, _>(VALUE_NAME), command()) {
        (Ok(current), Ok(ours)) => current.eq_ignore_ascii_case(&ours),
        _ => false,
    }
}

pub fn set_enabled(enabled: bool) -> Result<()> {
    if app::is_packaged() {
        return package::set_autostart(enabled);
    }
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if enabled {
        let (key, _) = hkcu.create_subkey(RUN_KEY).context("abrir chave Run")?;
        key.set_value(VALUE_NAME, &command()?)
            .context("gravar valor")?;
    } else {
        let key = hkcu
            .open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE)
            .context("abrir chave Run")?;
        match key.delete_value(VALUE_NAME) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e).context("apagar valor"),
        }
    }
    Ok(())
}
