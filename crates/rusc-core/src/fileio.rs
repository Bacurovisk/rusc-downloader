//! Escrita posicional no arquivo pré-alocado e Mark-of-the-Web.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

/// Escreve `buf` inteiro na posição `offset`, sem mover um cursor
/// compartilhado (várias conexões escrevem no mesmo arquivo em paralelo).
pub fn write_all_at(file: &File, mut buf: &[u8], mut offset: u64) -> io::Result<()> {
    while !buf.is_empty() {
        let n = write_at(file, buf, offset)?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "falha ao gravar no arquivo",
            ));
        }
        buf = &buf[n..];
        offset += n as u64;
    }
    Ok(())
}

#[cfg(windows)]
fn write_at(file: &File, buf: &[u8], offset: u64) -> io::Result<usize> {
    use std::os::windows::fs::FileExt;
    file.seek_write(buf, offset)
}

#[cfg(unix)]
fn write_at(file: &File, buf: &[u8], offset: u64) -> io::Result<usize> {
    use std::os::unix::fs::FileExt;
    file.write_at(buf, offset)
}

/// Caminho do arquivo em andamento (`nome.ext.rusc-part`). Ao terminar ele
/// é apenas renomeado: não existe etapa de "montar" partes.
pub fn part_path(final_path: &Path) -> PathBuf {
    let mut s = final_path.as_os_str().to_owned();
    s.push(".rusc-part");
    PathBuf::from(s)
}

/// Escolhe um nome livre na pasta: `arquivo.zip`, `arquivo (1).zip`, ...
/// Considera ocupado também o `.rusc-part` correspondente.
pub fn unique_path(dir: &Path, file_name: &str) -> PathBuf {
    unique_path_with(dir, file_name, |_| false)
}

/// Como [`unique_path`], mas também evita nomes para os quais `reserved`
/// devolve `true` (recebe só o nome do arquivo).
pub fn unique_path_with(dir: &Path, file_name: &str, reserved: impl Fn(&str) -> bool) -> PathBuf {
    let taken = |p: &Path| {
        p.exists()
            || part_path(p).exists()
            || p.file_name()
                .is_some_and(|n| reserved(&n.to_string_lossy()))
    };
    let first = dir.join(file_name);
    if !taken(&first) {
        return first;
    }
    let (stem, ext) = match file_name.rfind('.') {
        Some(i) if i > 0 => (&file_name[..i], &file_name[i..]),
        _ => (file_name, ""),
    };
    (1..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| !taken(p))
        .expect("sequência infinita")
}

/// Grava o Mark-of-the-Web (stream alternativo `Zone.Identifier`, zona
/// Internet) para o Windows/SmartScreen tratarem o arquivo como baixado.
#[cfg(windows)]
pub fn apply_mark_of_the_web(path: &Path, url: &str, referrer: Option<&str>) -> io::Result<()> {
    let mut ads = path.as_os_str().to_owned();
    ads.push(":Zone.Identifier");
    std::fs::write(PathBuf::from(ads), zone_identifier(url, referrer))
}

#[cfg(not(windows))]
pub fn apply_mark_of_the_web(_path: &Path, _url: &str, _referrer: Option<&str>) -> io::Result<()> {
    Ok(())
}

/// Conteúdo do `Zone.Identifier`. Remove usuário/senha das URLs.
pub fn zone_identifier(url: &str, referrer: Option<&str>) -> String {
    fn clean(u: &str) -> Option<String> {
        let mut u = reqwest::Url::parse(u).ok()?;
        if !matches!(u.scheme(), "http" | "https") {
            return None;
        }
        let _ = u.set_username("");
        let _ = u.set_password(None);
        Some(u.to_string())
    }
    let mut s = String::from("[ZoneTransfer]\r\nZoneId=3\r\n");
    if let Some(r) = referrer.and_then(clean) {
        s.push_str(&format!("ReferrerUrl={r}\r\n"));
    }
    if let Some(h) = clean(url) {
        s.push_str(&format!("HostUrl={h}\r\n"));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positional_writes() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("f.bin");
        let f = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&p)
            .unwrap();
        f.set_len(10).unwrap();
        write_all_at(&f, b"world", 5).unwrap();
        write_all_at(&f, b"hello", 0).unwrap();
        drop(f);
        assert_eq!(std::fs::read(&p).unwrap(), b"helloworld");
    }

    #[test]
    fn unique_names() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(unique_path(dir.path(), "a.zip"), dir.path().join("a.zip"));
        std::fs::write(dir.path().join("a.zip"), b"x").unwrap();
        assert_eq!(
            unique_path(dir.path(), "a.zip"),
            dir.path().join("a (1).zip")
        );
        std::fs::write(part_path(&dir.path().join("a (1).zip")), b"x").unwrap();
        assert_eq!(
            unique_path(dir.path(), "a.zip"),
            dir.path().join("a (2).zip")
        );
        std::fs::write(dir.path().join("LEIAME"), b"x").unwrap();
        assert_eq!(
            unique_path(dir.path(), "LEIAME"),
            dir.path().join("LEIAME (1)")
        );
    }

    #[test]
    fn zone_identifier_strips_credentials() {
        let z = zone_identifier(
            "https://user:pw@ex.com/a.zip",
            Some("https://ex.com/pagina"),
        );
        assert!(z.starts_with("[ZoneTransfer]\r\nZoneId=3\r\n"));
        assert!(z.contains("HostUrl=https://ex.com/a.zip\r\n"));
        assert!(z.contains("ReferrerUrl=https://ex.com/pagina\r\n"));
        assert!(!z.contains("pw"));
    }
}
