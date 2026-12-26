//! Verificação de um arquivo com o Microsoft Defender (`MpCmdRun.exe`).
//!
//! O programa só existe enquanto verifica. Usamos `-DisableRemediation`: o
//! Defender apenas informa o que achou, e assim o código de saída distingue
//! "limpo" de "ameaça" (sem isso, uma ameaça já removida também devolve 0).
//! Nada é apagado por nós.

use rusc_i18n::{n_, t, tr};
use rusc_ipc::ScanState;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use tracing::warn;

use crate::proc;

/// Tempo máximo de uma verificação (arquivos compactados enormes demoram).
const TIMEOUT: Duration = Duration::from_secs(60 * 60);

/// Quanto ler do fim do registro do `MpCmdRun` (ele só cresce).
const LOG_TAIL: u64 = 64 * 1024;

const DISABLED: &str = n_!("o Microsoft Defender está desativado neste PC");

/// O `MpCmdRun.exe` mais novo instalado. As atualizações do Defender ficam em
/// `ProgramData`; a cópia de `Program Files` é a que veio com o Windows.
pub fn find() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let base = |var: &str| std::env::var_os(var).map(PathBuf::from);
    let updated =
        base("ProgramData").and_then(|d| newest(&d.join(r"Microsoft\Windows Defender\Platform")));
    updated.or_else(|| {
        base("ProgramFiles")
            .map(|d| d.join(r"Windows Defender\MpCmdRun.exe"))
            .filter(|p| p.is_file())
    })
}

/// Pastas com nome de versão, como `4.18.25110.5-0`.
fn newest(platform: &Path) -> Option<PathBuf> {
    std::fs::read_dir(platform)
        .ok()?
        .flatten()
        .map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let version: Vec<u32> = name
                .split(['.', '-'])
                .map(|p| p.parse().unwrap_or(0))
                .collect();
            (version, e.path().join("MpCmdRun.exe"))
        })
        .filter(|(_, exe)| exe.is_file())
        .max()
        .map(|(_, exe)| exe)
}

/// Verifica um arquivo. Nunca falha: o que der errado vira [`ScanState::Failed`].
pub async fn scan(exe: Option<&Path>, file: &Path) -> ScanState {
    let failed = |reason: String| ScanState::Failed { reason };
    let Some(exe) = exe else {
        return failed(t!("o Microsoft Defender não foi encontrado"));
    };
    // Pode ser a pasta de um post com várias fotos.
    if !file.exists() {
        return failed(t!("o arquivo não está mais na pasta"));
    }
    let mut cmd = proc::command(exe);
    cmd.args(["-Scan", "-ScanType", "3", "-DisableRemediation", "-File"])
        .arg(file);
    let started = SystemTime::now();
    let output = async {
        // `_tree` encerra o programa se esta tarefa for cancelada.
        let (child, _tree) = proc::spawn(&mut cmd)?;
        child.wait_with_output().await
    };
    let output = match tokio::time::timeout(TIMEOUT, output).await {
        Err(_) => return failed(t!("a verificação demorou demais")),
        Ok(Err(e)) => return failed(t!("não foi possível iniciar o Defender: {e}", e)),
        Ok(Ok(o)) => o,
    };
    // A proteção em tempo real pode agir quando o arquivo é lido.
    if !file.exists() {
        return ScanState::Removed;
    }
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let state = interpret(output.status.code(), &text);
    if !matches!(state, ScanState::Failed { .. }) {
        return state;
    }
    // O motivo de um erro genérico (0x80004005) só aparece no registro dele.
    let log = last_run(&std::env::temp_dir().join("MpCmdRun.log"), started).unwrap_or_default();
    warn!("o Defender não verificou o arquivo: {}\n{log}", text.trim());
    if says_disabled(&log) {
        return failed(tr(DISABLED));
    }
    state
}

/// Trecho da última execução no registro do `MpCmdRun`, se ele foi gravado
/// depois de `since`.
fn last_run(log: &Path, since: SystemTime) -> Option<String> {
    let mut file = std::fs::File::open(log).ok()?;
    let meta = file.metadata().ok()?;
    if meta.modified().ok()? < since {
        return None;
    }
    file.seek(SeekFrom::Start(meta.len().saturating_sub(LOG_TAIL)))
        .ok()?;
    let mut bytes = Vec::new();
    file.take(LOG_TAIL).read_to_end(&mut bytes).ok()?;
    // O registro é UTF-16; as mensagens são ASCII, então basta tirar os zeros.
    bytes.retain(|&b| b != 0);
    let text = String::from_utf8_lossy(&bytes);
    let start = text.rfind("Command Line").unwrap_or(0);
    Some(text[start..].trim().to_owned())
}

fn says_disabled(log: &str) -> bool {
    log.contains("Product/Feature disabled")
}

/// Saída 0 = nada encontrado; 2 = ameaça **ou** erro, que só o texto distingue.
fn interpret(code: Option<i32>, text: &str) -> ScanState {
    if code == Some(0) {
        return ScanState::Clean;
    }
    if let Some(name) = threat_name(text) {
        return ScanState::Threat { name: Some(name) };
    }
    let reason = match error_code(text) {
        // Serviço parado: em geral, há outro antivírus no lugar.
        Some(0x8007_06BA | 0x8001_06BA) | Some(0x8007_0422) => tr(DISABLED),
        Some(hr) => t!("erro 0x{hr} do Defender", hr = format!("{hr:08X}")),
        None if code == Some(2) => return ScanState::Threat { name: None },
        None => t!("o Defender terminou com erro"),
    };
    ScanState::Failed { reason }
}

/// Primeiro valor com cara de nome de ameaça (`Tipo:Plataforma/Família`), sem
/// depender do idioma dos rótulos: `Threat   : Virus:DOS/EICAR_Test_File`.
fn threat_name(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let value = line
            .split_once(" : ")
            .or_else(|| line.split_once(": "))?
            .1
            .trim();
        let (kind, rest) = value.split_once(':')?;
        let ok = kind.len() > 1
            && kind.bytes().all(|b| b.is_ascii_alphanumeric())
            && !rest.starts_with('/')
            && rest.contains('/')
            && !value.contains([' ', '\\']);
        ok.then(|| value.to_owned())
    })
}

/// `CmdTool: Failed with hr = 0x80508023. Check ...`
fn error_code(text: &str) -> Option<u32> {
    let rest = text.split_once("hr = 0x")?.1;
    let digits = rest
        .find(|c: char| !c.is_ascii_hexdigit())
        .unwrap_or(rest.len());
    u32::from_str_radix(&rest[..digits], 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FOUND: &str = "Scan starting...\r\nScan finished.\r\n\
        Scanning C:\\Downloads\\a: b.zip found 1 threats.\r\n\r\n\
        <===========================LIST OF DETECTED THREATS==========================>\r\n\
        ----------------------------- Threat information ------------------------------\r\n\
        Threat                  : Virus:DOS/EICAR_Test_File\r\n\
        Resources               : 1 total\r\n\
        \x20   file                : C:\\Downloads\\a.zip\r\n";

    #[test]
    fn reads_the_result() {
        assert_eq!(interpret(Some(0), "found no threats"), ScanState::Clean);
        assert_eq!(
            interpret(Some(2), FOUND),
            ScanState::Threat {
                name: Some("Virus:DOS/EICAR_Test_File".into())
            }
        );
        assert_eq!(interpret(Some(2), ""), ScanState::Threat { name: None });
        let failed = |r: &str| ScanState::Failed { reason: r.into() };
        assert_eq!(
            interpret(
                Some(2),
                "CmdTool: Failed with hr = 0x800106BA. Check C:\\x.log"
            ),
            failed(DISABLED)
        );
        assert_eq!(
            interpret(
                Some(2),
                "CmdTool: Failed with hr = 0x80508023. Check C:\\x.log"
            ),
            failed("erro 0x80508023 do Defender")
        );
        assert_eq!(interpret(None, ""), failed("o Defender terminou com erro"));
    }

    #[test]
    fn finds_the_reason_in_the_log() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("MpCmdRun.log");
        let write = |text: &str| {
            let utf16: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
            std::fs::write(&log, utf16).unwrap();
        };
        let old = SystemTime::UNIX_EPOCH;
        let (off, on) = (
            "MpCmdRun: Command Line: a\r\nWARN: Product/Feature disabled\r\n",
            "MpCmdRun: Command Line: b\r\nERROR: outro\r\n",
        );
        write(&format!("{on}{off}"));
        assert!(says_disabled(&last_run(&log, old).unwrap()));
        // Só vale a última execução, e só se for a nossa.
        write(&format!("{off}{on}"));
        assert!(!says_disabled(&last_run(&log, old).unwrap()));
        let later = SystemTime::now() + Duration::from_secs(60);
        assert_eq!(last_run(&log, later), None);
        assert_eq!(last_run(&dir.path().join("nada"), old), None);
    }

    #[test]
    fn picks_the_newest_version() {
        let dir = tempfile::tempdir().unwrap();
        for v in [
            "4.18.9000.7-0",
            "4.18.25110.5-0",
            "4.18.25110.12-0",
            "4.19.1.1-0",
        ] {
            std::fs::create_dir(dir.path().join(v)).unwrap();
            if !v.starts_with("4.19") {
                std::fs::write(dir.path().join(v).join("MpCmdRun.exe"), b"").unwrap();
            }
        }
        let exe = newest(dir.path()).unwrap();
        assert!(exe.parent().unwrap().ends_with("4.18.25110.12-0"));
        assert_eq!(newest(&dir.path().join("nada")), None);
    }
}
