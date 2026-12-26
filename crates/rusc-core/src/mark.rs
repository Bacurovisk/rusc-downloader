//! Mark-of-the-Web: registra que o arquivo veio da internet, para o Windows,
//! o SmartScreen e o Office tratarem-no com o cuidado devido.
//!
//! O caminho principal é a API oficial, `IAttachmentExecute` (a mesma dos
//! navegadores): ela segue as políticas do Windows, grava o fluxo
//! `Zone.Identifier` e entrega o arquivo ao antivírus registrado. Se ela não
//! estiver disponível, gravamos o fluxo diretamente.

use rusc_i18n::t;
use std::fmt;
use std::io;
use std::path::Path;

/// `INTERNET_MAX_URL_LENGTH`: o Windows não aceita endereços maiores aqui.
#[cfg_attr(not(windows), allow(dead_code))]
const MAX_URL: usize = 2083;

#[derive(Debug)]
pub enum Error {
    /// O arquivo foi apagado pelo antivírus ou por uma política do Windows.
    Blocked(String),
    /// Não deu para gravar a marca; o arquivo está intacto.
    Io(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Blocked(why) => f.write_str(why),
            Self::Io(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

/// Marca o arquivo pronto. Pode demorar (o antivírus lê o arquivo inteiro):
/// chame fora das threads assíncronas.
#[cfg(windows)]
pub fn apply(path: &Path, url: &str, referrer: Option<&str>) -> Result<(), Error> {
    let source = clean(url);
    let referrer = referrer.and_then(clean);
    let size = std::fs::metadata(path).map_err(Error::Io)?.len();
    // A API pode apagar arquivos vazios.
    if size > 0 {
        match attachment::save(path, source.as_deref(), referrer.as_deref()) {
            Ok(saved) => {
                return match path.try_exists() {
                    Ok(false) => Err(Error::Blocked(blocked_reason(saved))),
                    // Um erro que deixou o arquivo no lugar não o condena (os
                    // navegadores fazem o mesmo), mas a marca pode faltar.
                    _ if saved < 0 => write_stream(path, source.as_deref(), referrer.as_deref()),
                    _ => Ok(()),
                };
            }
            Err(e) => tracing::warn!("IAttachmentExecute indisponível: {e}"),
        }
    }
    write_stream(path, source.as_deref(), referrer.as_deref())
}

#[cfg(not(windows))]
pub fn apply(_path: &Path, _url: &str, _referrer: Option<&str>) -> Result<(), Error> {
    Ok(())
}

/// Grava o fluxo alternativo `Zone.Identifier` sem passar pela API.
#[cfg(windows)]
fn write_stream(path: &Path, source: Option<&str>, referrer: Option<&str>) -> Result<(), Error> {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    std::fs::write(stream, zone_identifier(source, referrer)).map_err(Error::Io)
}

/// Por que o arquivo sumiu, pelo código que `Save` devolveu.
#[cfg_attr(not(windows), allow(dead_code))]
fn blocked_reason(hresult: i32) -> String {
    match hresult as u32 {
        // INET_E_SECURITY_PROBLEM
        0x800C_000E => t!("o Windows bloqueou o arquivo pela política de segurança"),
        // E_FAIL
        0x8000_4005 => t!("o antivírus encontrou uma ameaça e removeu o arquivo"),
        code => {
            t!(
                "o arquivo foi removido na verificação de segurança do Windows (0x{code})",
                code = format!("{code:08X}")
            )
        }
    }
}

/// Endereço sem usuário, senha nem âncora. `None` se não for http(s) ou se
/// for longo demais.
#[cfg_attr(not(windows), allow(dead_code))]
fn clean(url: &str) -> Option<String> {
    let mut u = reqwest::Url::parse(url).ok()?;
    if !matches!(u.scheme(), "http" | "https") {
        return None;
    }
    let _ = u.set_username("");
    let _ = u.set_password(None);
    u.set_fragment(None);
    Some(String::from(u)).filter(|u| u.len() <= MAX_URL)
}

/// Conteúdo do `Zone.Identifier` (zona 3 = Internet), igual ao da API.
#[cfg_attr(not(windows), allow(dead_code))]
fn zone_identifier(source: Option<&str>, referrer: Option<&str>) -> String {
    let mut s = String::from("[ZoneTransfer]\r\nZoneId=3\r\n");
    if let Some(r) = referrer {
        s.push_str(&format!("ReferrerUrl={r}\r\n"));
    }
    s.push_str(&format!(
        "HostUrl={}\r\n",
        source.unwrap_or("about:internet")
    ));
    s
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod attachment {
    use std::path::Path;
    use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
    use windows::Win32::UI::Shell::{AttachmentServices, IAttachmentExecute};
    use windows::core::{GUID, HSTRING, Result};

    /// Identifica o Rusc para o Windows. Valor fixo, gerado para este projeto.
    const CLIENT: GUID = GUID::from_u128(0x07e87778_005b_4796_a35a_955304146bbf);

    /// Devolve o código de `Save`; `Err` se nem deu para chamá-lo.
    pub fn save(path: &Path, source: Option<&str>, referrer: Option<&str>) -> Result<i32> {
        let _com = crate::com::Com::new()?;
        // SAFETY: COM está ligado nesta thread e as cadeias vivem até o fim de
        // cada chamada. `services` é liberado antes de `_com`.
        unsafe {
            let services: IAttachmentExecute =
                CoCreateInstance(&AttachmentServices, None, CLSCTX_ALL)?;
            services.SetClientGuid(&CLIENT)?;
            services.SetLocalPath(&HSTRING::from(path))?;
            // "about:internet" é sempre a zona Internet.
            services.SetSource(&HSTRING::from(source.unwrap_or("about:internet")))?;
            if let Some(r) = referrer {
                services.SetReferrer(&HSTRING::from(r))?;
            }
            Ok(services.Save().map_or_else(|e| e.code().0, |()| 0))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_content() {
        let source = clean("https://user:pw@ex.com/a.zip#x");
        assert_eq!(source.as_deref(), Some("https://ex.com/a.zip"));
        assert_eq!(
            zone_identifier(source.as_deref(), Some("https://ex.com/pagina")),
            "[ZoneTransfer]\r\nZoneId=3\r\nReferrerUrl=https://ex.com/pagina\r\n\
             HostUrl=https://ex.com/a.zip\r\n"
        );
        assert!(zone_identifier(None, None).ends_with("HostUrl=about:internet\r\n"));
    }

    #[test]
    fn rejects_other_urls() {
        assert_eq!(clean("C:\\pasta\\a.zip"), None);
        assert_eq!(clean("file:///c:/a.zip"), None);
        assert_eq!(
            clean(&format!("https://ex.com/{}", "a".repeat(MAX_URL))),
            None
        );
        // Quebras de linha não chegam ao arquivo da marca.
        assert_eq!(
            clean("https://ex.com/a\r\nZoneId=0").as_deref(),
            Some("https://ex.com/aZoneId=0")
        );
    }

    #[test]
    fn explains_why_the_file_is_gone() {
        assert!(blocked_reason(0x8000_4005_u32 as i32).contains("antivírus"));
        assert!(blocked_reason(0x800C_000E_u32 as i32).contains("política"));
        assert!(blocked_reason(0).contains("0x00000000"));
    }

    #[cfg(windows)]
    #[test]
    fn marks_files_on_windows() {
        let dir = tempfile::tempdir().unwrap();
        let read = |p: &Path| {
            let mut s = p.as_os_str().to_owned();
            s.push(":Zone.Identifier");
            std::fs::read_to_string(s).unwrap()
        };
        // Pela API.
        let file = dir.path().join("a.bin");
        std::fs::write(&file, b"conteudo").unwrap();
        apply(&file, "https://example.com/a.bin", None).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"conteudo");
        assert!(read(&file).contains("ZoneId=3"));
        // Vazio: direto no fluxo.
        let empty = dir.path().join("vazio.txt");
        std::fs::write(&empty, b"").unwrap();
        apply(&empty, "https://example.com/v.txt", None).unwrap();
        assert!(read(&empty).contains("HostUrl=https://example.com/v.txt"));
    }
}
