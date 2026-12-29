//! O que muda conforme a forma de instalação: a cópia da Microsoft Store roda
//! dentro de um pacote (MSIX), com pastas e regras próprias.

use std::path::PathBuf;
use std::sync::OnceLock;

/// Argumento para iniciar o núcleo sem abrir a janela. Só faz diferença na
/// cópia da loja, em que abrir pelo menu Iniciar não passa argumento nenhum.
pub const TRAY_ONLY: &str = "--tray";

/// Nome de família do pacote, se este processo veio da Microsoft Store.
pub fn package_family() -> Option<&'static str> {
    static FAMILY: OnceLock<Option<String>> = OnceLock::new();
    FAMILY.get_or_init(read_package_family).as_deref()
}

/// Esta cópia veio da Microsoft Store?
pub fn is_packaged() -> bool {
    package_family().is_some()
}

/// Pasta da lista, das configurações e do resto dos dados.
///
/// Na cópia da loja é a pasta que o Windows dá ao pacote. As gravações em
/// outras partes de `AppData` iriam para uma área que os navegadores não
/// enxergam, e esta o Windows apaga ao desinstalar.
pub fn data_dir() -> Option<PathBuf> {
    let local = dirs::data_local_dir()?;
    Some(match package_family() {
        Some(family) => local.join("Packages").join(family).join("LocalState"),
        None => local.join("Rusc Downloader"),
    })
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn read_package_family() -> Option<String> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::Storage::Packaging::Appx::GetCurrentPackageFamilyName;
    // PACKAGE_FAMILY_NAME_MAX_LENGTH é 64; sobra espaço para o zero final.
    let mut name = [0u16; 128];
    let mut len = name.len() as u32;
    // SAFETY: `len` diz o tamanho do buffer, em caracteres.
    let rc = unsafe { GetCurrentPackageFamilyName(&mut len, name.as_mut_ptr()) };
    if rc != ERROR_SUCCESS {
        return None;
    }
    let end = name.iter().position(|&c| c == 0)?;
    Some(String::from_utf16_lossy(&name[..end]))
}

#[cfg(not(windows))]
fn read_package_family() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Os testes nunca rodam dentro do pacote.
    #[test]
    fn regular_copy() {
        assert!(!is_packaged());
        assert!(data_dir().unwrap().ends_with("Rusc Downloader"));
    }
}
