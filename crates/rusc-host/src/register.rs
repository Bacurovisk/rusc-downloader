//! Registro do host de native messaging no Chrome, Edge e Chromium.
//!
//! O navegador acha o host por uma chave em `HKCU` cujo valor padrão aponta
//! para um manifesto JSON. Tudo fica no perfil do usuário: não precisa de
//! administrador.

use anyhow::{Context, Result};
use serde_json::json;
use std::path::{Path, PathBuf};

/// Nome do host (o mesmo usado em `chrome.runtime.sendNativeMessage`).
pub const HOST_NAME: &str = "rusc.downloader";

/// ID da extensão carregada sem empacotar a partir de `extension/`. É fixo
/// porque o `manifest.json` dela traz a chave pública (campo `key`).
pub const EXTENSION_ID: &str = "fpdmlbnfgnmbndknmipdohabmeohhjgo";

/// Chaves (em `HKCU`) onde cada navegador procura hosts.
pub const BROWSER_KEYS: &[(&str, &str)] = &[
    (
        "Google Chrome",
        r"Software\Google\Chrome\NativeMessagingHosts",
    ),
    (
        "Microsoft Edge",
        r"Software\Microsoft\Edge\NativeMessagingHosts",
    ),
    ("Chromium", r"Software\Chromium\NativeMessagingHosts"),
];

/// Um ID de extensão do Chrome tem 32 letras de `a` a `p`.
pub fn is_valid_extension_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b))
}

/// Conteúdo do manifesto do host.
pub fn manifest_json(host_exe: &Path, extension_ids: &[String]) -> String {
    let origins: Vec<String> = extension_ids
        .iter()
        .map(|id| format!("chrome-extension://{id}/"))
        .collect();
    let v = json!({
        "name": HOST_NAME,
        "description": "Rusc Downloader",
        "path": host_exe.to_string_lossy(),
        "type": "stdio",
        "allowed_origins": origins,
    });
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

/// Onde o manifesto é gravado: `%LOCALAPPDATA%\Rusc Downloader\`.
pub fn manifest_path() -> Result<PathBuf> {
    let dir = dirs::data_local_dir()
        .context("pasta de dados do usuário não encontrada")?
        .join("Rusc Downloader");
    Ok(dir.join(format!("{HOST_NAME}.json")))
}

/// Grava o manifesto e as chaves do registro.
pub fn install(extra_ids: &[String]) -> Result<()> {
    let exe = std::env::current_exe().context("caminho do rusc-host não encontrado")?;
    let mut ids = vec![EXTENSION_ID.to_owned()];
    for id in extra_ids {
        anyhow::ensure!(
            is_valid_extension_id(id),
            "ID de extensão inválido: {id} (são 32 letras de a até p)"
        );
        if !ids.contains(id) {
            ids.push(id.clone());
        }
    }
    let manifest = manifest_path()?;
    if let Some(dir) = manifest.parent() {
        std::fs::create_dir_all(dir)
            .with_context(|| format!("não foi possível criar {}", dir.display()))?;
    }
    std::fs::write(&manifest, manifest_json(&exe, &ids))
        .with_context(|| format!("não foi possível gravar {}", manifest.display()))?;
    println!("Manifesto gravado em {}", manifest.display());
    println!("Host: {}", exe.display());
    for id in &ids {
        println!("Extensão autorizada: {id}");
    }
    registry::write(&manifest)?;
    println!("Pronto. Recarregue a extensão no navegador (ou reinicie o navegador).");
    Ok(())
}

/// Remove as chaves do registro e o manifesto.
pub fn uninstall() -> Result<()> {
    registry::remove()?;
    let manifest = manifest_path()?;
    match std::fs::remove_file(&manifest) {
        Ok(()) => println!("Manifesto removido: {}", manifest.display()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e).context("não foi possível remover o manifesto"),
    }
    Ok(())
}

#[cfg(windows)]
mod registry {
    use super::{BROWSER_KEYS, HOST_NAME};
    use anyhow::{Context, Result};
    use std::path::Path;
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    pub fn write(manifest: &Path) -> Result<()> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let value = manifest.to_string_lossy().into_owned();
        for (browser, base) in BROWSER_KEYS {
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
        for (browser, base) in BROWSER_KEYS {
            let path = format!(r"{base}\{HOST_NAME}");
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
    use super::{BROWSER_KEYS, HOST_NAME};
    use anyhow::Result;
    use std::path::Path;

    pub fn write(manifest: &Path) -> Result<()> {
        for (browser, base) in BROWSER_KEYS {
            println!(
                "(fora do Windows) {browser}: HKCU\\{base}\\{HOST_NAME} = {}",
                manifest.display()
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
    }

    #[test]
    fn extension_id_validation() {
        assert!(is_valid_extension_id(EXTENSION_ID));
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
