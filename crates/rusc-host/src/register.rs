//! Registro do host de native messaging no Chrome, Edge, Chromium e Firefox.
//!
//! O navegador acha o host por uma chave em `HKCU` cujo valor padrão aponta
//! para um manifesto JSON. O do Firefox é outro arquivo, porque autoriza a
//! extensão de um jeito diferente. Tudo fica no perfil do usuário: não
//! precisa de administrador.

use anyhow::{Context, Result};
use rusc_ipc::app;
use serde_json::json;
use std::path::{Path, PathBuf};

/// Nome do host (o mesmo usado em `chrome.runtime.sendNativeMessage`).
pub const HOST_NAME: &str = "rusc.downloader";

/// ID da extensão carregada sem empacotar a partir de `extension/`. É fixo
/// porque o `manifest.json` dela traz a chave pública (campo `key`).
pub const EXTENSION_ID: &str = "fpdmlbnfgnmbndknmipdohabmeohhjgo";

/// ID que a Chrome Web Store deu à extensão. Também vale no Edge e no Brave,
/// que instalam dessa loja.
pub const CHROME_STORE_ID: &str = "nolnkpgjmjgjnlchkjglelpeffgcedak";

/// ID que a loja do Edge deu à extensão.
pub const EDGE_STORE_ID: &str = "lpmcfpcfpfgjfpclnpebcanplohmamfk";

/// ID da extensão no Firefox (`browser_specific_settings` do `manifest.json`).
pub const FIREFOX_ID: &str = "rusc-downloader@bacurovisk.github.io";

/// Formato do manifesto que o navegador lê.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Chromium,
    Firefox,
}

/// Navegadores e a chave (em `HKCU`) onde cada um procura hosts.
pub const BROWSER_KEYS: &[(&str, Family, &str)] = &[
    (
        "Google Chrome",
        Family::Chromium,
        r"Software\Google\Chrome\NativeMessagingHosts",
    ),
    (
        "Microsoft Edge",
        Family::Chromium,
        r"Software\Microsoft\Edge\NativeMessagingHosts",
    ),
    (
        "Chromium",
        Family::Chromium,
        r"Software\Chromium\NativeMessagingHosts",
    ),
    (
        "Firefox",
        Family::Firefox,
        r"Software\Mozilla\NativeMessagingHosts",
    ),
];

/// Um ID de extensão do Chrome tem 32 letras de `a` a `p`.
pub fn is_valid_extension_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b))
}

/// Conteúdo do manifesto do host. `chrome_ids` só vale para os Chromium.
pub fn manifest_json(family: Family, host_exe: &Path, chrome_ids: &[String]) -> String {
    let mut v = json!({
        "name": HOST_NAME,
        "description": "Rusc Downloader",
        "path": host_exe.to_string_lossy(),
        "type": "stdio",
    });
    match family {
        Family::Chromium => {
            v["allowed_origins"] = chrome_ids
                .iter()
                .map(|id| format!("chrome-extension://{id}/"))
                .collect();
        }
        Family::Firefox => v["allowed_extensions"] = json!([FIREFOX_ID]),
    }
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

/// Alias que o Windows cria para o host da cópia da Microsoft Store.
const STORE_ALIAS: &str = r"Microsoft\WindowsApps\rusc-host.exe";

/// Caminho do host para o navegador abrir.
///
/// Na cópia da Microsoft Store a pasta muda a cada versão, e o navegador
/// pode chamar o host antes de o núcleo refazer o registro. Vale então o
/// alias do pacote, que é fixo. O Firefox pode recusar o alias, que é um tipo
/// de link, e chega a ele por um `.bat` na pasta de dados.
fn host_exe(family: Family) -> Result<PathBuf> {
    let exe = std::env::current_exe().context("caminho do rusc-host não encontrado")?;
    if !app::is_packaged() {
        return Ok(exe);
    }
    // O usuário pode desligar o alias nas configurações do Windows.
    let alias = dirs::data_local_dir()
        .map(|d| d.join(STORE_ALIAS))
        .filter(|a| a.symlink_metadata().is_ok());
    if family == Family::Chromium {
        return Ok(alias.unwrap_or(exe));
    }
    let target = match alias {
        // Pela variável, para um nome de usuário com acento não depender da
        // página de código do console.
        Some(_) => format!(r"%LOCALAPPDATA%\{STORE_ALIAS}"),
        None => exe.to_string_lossy().into_owned(),
    };
    let script = store_script()?;
    if let Some(dir) = script.parent() {
        std::fs::create_dir_all(dir)
            .with_context(|| format!("não foi possível criar {}", dir.display()))?;
    }
    std::fs::write(&script, script_text(&target))
        .with_context(|| format!("não foi possível gravar {}", script.display()))?;
    Ok(script)
}

/// O `.bat` que o Firefox abre na cópia da loja.
fn store_script() -> Result<PathBuf> {
    let dir = app::data_dir().context("pasta de dados do usuário não encontrada")?;
    Ok(dir.join("rusc-host.bat"))
}

/// Sem repassar argumentos: o modo ponte não os usa.
fn script_text(host: &str) -> String {
    format!("@echo off\r\n\"{host}\"\r\n")
}

/// Onde o manifesto é gravado: a pasta de dados do Rusc.
pub fn manifest_path(family: Family) -> Result<PathBuf> {
    let dir = app::data_dir().context("pasta de dados do usuário não encontrada")?;
    Ok(dir.join(match family {
        Family::Chromium => format!("{HOST_NAME}.json"),
        Family::Firefox => format!("{HOST_NAME}.firefox.json"),
    }))
}

/// Grava os manifestos e as chaves do registro.
pub fn install(extra_ids: &[String]) -> Result<()> {
    let mut ids = [CHROME_STORE_ID, EDGE_STORE_ID, EXTENSION_ID]
        .map(str::to_owned)
        .to_vec();
    for id in extra_ids {
        anyhow::ensure!(
            is_valid_extension_id(id),
            "ID de extensão inválido: {id} (são 32 letras de a até p)"
        );
        if !ids.contains(id) {
            ids.push(id.clone());
        }
    }
    for family in [Family::Chromium, Family::Firefox] {
        let exe = host_exe(family)?;
        let manifest = manifest_path(family)?;
        if let Some(dir) = manifest.parent() {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("não foi possível criar {}", dir.display()))?;
        }
        std::fs::write(&manifest, manifest_json(family, &exe, &ids))
            .with_context(|| format!("não foi possível gravar {}", manifest.display()))?;
        println!("Manifesto gravado em {}", manifest.display());
        println!("Host: {}", exe.display());
    }
    for id in ids.iter().map(String::as_str).chain([FIREFOX_ID]) {
        println!("Extensão autorizada: {id}");
    }
    registry::write()?;
    println!("Pronto. Recarregue a extensão no navegador (ou reinicie o navegador).");
    Ok(())
}

/// Remove as chaves do registro e os manifestos.
pub fn uninstall() -> Result<()> {
    registry::remove()?;
    let files = [
        manifest_path(Family::Chromium)?,
        manifest_path(Family::Firefox)?,
        store_script()?,
    ];
    for file in files {
        match std::fs::remove_file(&file) {
            Ok(()) => println!("Arquivo removido: {}", file.display()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(e)
                    .with_context(|| format!("não foi possível apagar {}", file.display()));
            }
        }
    }
    Ok(())
}

#[cfg(windows)]
mod registry {
    use super::{BROWSER_KEYS, HOST_NAME, manifest_path};
    use anyhow::{Context, Result};
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    pub fn write() -> Result<()> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        for (browser, family, base) in BROWSER_KEYS {
            let value = manifest_path(*family)?.to_string_lossy().into_owned();
            let path = format!(r"{base}\{HOST_NAME}");
            let (key, _) = hkcu
                .create_subkey(&path)
                .with_context(|| format!("não foi possível criar HKCU\\{path}"))?;
            key.set_value("", &value)
                .with_context(|| format!("não foi possível gravar HKCU\\{path}"))?;
            println!("Registrado para {browser}: HKCU\\{path}");
        }
        Ok(())
    }

    pub fn remove() -> Result<()> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        for (browser, family, base) in BROWSER_KEYS {
            let path = format!(r"{base}\{HOST_NAME}");
            // A chave é uma só: se outra cópia do Rusc (a da loja ou a do
            // instalador) se registrou depois, ela continua valendo.
            let current = hkcu
                .open_subkey(&path)
                .and_then(|key| key.get_value::<String, _>(""));
            let own = manifest_path(*family)?;
            if current.is_ok_and(|c| !c.eq_ignore_ascii_case(&own.to_string_lossy())) {
                println!("Mantido em {browser}: o registro é de outra cópia do Rusc");
                continue;
            }
            match hkcu.delete_subkey_all(&path) {
                Ok(()) => println!("Removido de {browser}: HKCU\\{path}"),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => {
                    return Err(e).with_context(|| format!("não foi possível apagar HKCU\\{path}"));
                }
            }
        }
        Ok(())
    }
}

/// Fora do Windows não há registro; o manifesto basta para testes.
#[cfg(not(windows))]
mod registry {
    use super::{BROWSER_KEYS, HOST_NAME, manifest_path};
    use anyhow::Result;

    pub fn write() -> Result<()> {
        for (browser, family, base) in BROWSER_KEYS {
            println!(
                "(fora do Windows) {browser}: HKCU\\{base}\\{HOST_NAME} = {}",
                manifest_path(*family)?.display()
            );
        }
        Ok(())
    }

    pub fn remove() -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine as _;
    use sha2::{Digest, Sha256};

    #[test]
    fn manifest_shape() {
        let m = manifest_json(
            Family::Chromium,
            Path::new(r"C:\Rusc\rusc-host.exe"),
            &[EXTENSION_ID.to_owned()],
        );
        let v: serde_json::Value = serde_json::from_str(&m).unwrap();
        assert_eq!(v["name"], HOST_NAME);
        assert_eq!(v["type"], "stdio");
        assert_eq!(v["path"], r"C:\Rusc\rusc-host.exe");
        assert_eq!(
            v["allowed_origins"][0],
            format!("chrome-extension://{EXTENSION_ID}/")
        );
        assert!(v.get("allowed_extensions").is_none());
    }

    #[test]
    fn firefox_manifest_shape() {
        let m = manifest_json(Family::Firefox, Path::new(r"C:\Rusc\rusc-host.exe"), &[]);
        let v: serde_json::Value = serde_json::from_str(&m).unwrap();
        assert_eq!(v["name"], HOST_NAME);
        assert_eq!(v["allowed_extensions"], json!([FIREFOX_ID]));
        assert!(v.get("allowed_origins").is_none());
    }

    #[test]
    fn store_script_is_quiet() {
        // Qualquer texto a mais na saída estragaria a conversa com o navegador.
        assert_eq!(
            script_text(r"%LOCALAPPDATA%\x.exe"),
            "@echo off\r\n\"%LOCALAPPDATA%\\x.exe\"\r\n"
        );
    }

    #[test]
    fn firefox_id_matches_manifest() {
        let manifest: serde_json::Value =
            serde_json::from_str(include_str!("../../../extension/manifest.json")).unwrap();
        assert_eq!(
            manifest["browser_specific_settings"]["gecko"]["id"],
            FIREFOX_ID
        );
    }

    #[test]
    fn extension_id_validation() {
        assert!(is_valid_extension_id(EXTENSION_ID));
        assert!(is_valid_extension_id(CHROME_STORE_ID));
        assert!(is_valid_extension_id(EDGE_STORE_ID));
        assert!(!is_valid_extension_id("abc"));
        assert!(!is_valid_extension_id(&"z".repeat(32)));
    }

    /// O ID fixo tem que bater com a chave do `extension/manifest.json`
    /// (ID = primeiros 16 bytes do SHA-256 da chave, em letras a–p).
    #[test]
    fn extension_id_matches_manifest_key() {
        let manifest: serde_json::Value =
            serde_json::from_str(include_str!("../../../extension/manifest.json")).unwrap();
        let key = manifest["key"].as_str().unwrap();
        let der = base64::engine::general_purpose::STANDARD
            .decode(key)
            .unwrap();
        let hash = Sha256::digest(&der);
        let id: String = hash[..16]
            .iter()
            .flat_map(|b| [b >> 4, b & 0xf])
            .map(|n| (b'a' + n) as char)
            .collect();
        assert_eq!(id, EXTENSION_ID);
    }

    #[test]
    fn host_name_matches_extension() {
        let bg = include_str!("../../../extension/background.js");
        assert!(bg.contains(&format!("\"{HOST_NAME}\"")));
    }
}
