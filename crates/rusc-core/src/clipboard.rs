//! Links copiados para a área de transferência.
//!
//! Aqui fica só a decisão, igual em qualquer sistema: o texto copiado é um
//! link de arquivo? Já foi oferecido? Quem escuta a área de transferência é o
//! executável do núcleo (só no Windows, com `AddClipboardFormatListener`).

use reqwest::Url;
use std::collections::VecDeque;

use crate::{http, video};

/// Texto maior que isso não é um link só; nem vale ler.
pub const MAX_TEXT_LEN: usize = 4096;

/// Extensões que indicam um arquivo para baixar (sempre em minúsculas).
/// Páginas e imagens ficam de fora: são copiadas o tempo todo para outros fins.
pub const EXTENSIONS: &[&str] = &[
    // Compactados
    "7z",
    "bz2",
    "cab",
    "gz",
    "rar",
    "tar",
    "tgz",
    "xz",
    "zip",
    "zst",
    // Programas e pacotes
    "apk",
    "appimage",
    "appx",
    "appxbundle",
    "deb",
    "dmg",
    "exe",
    "jar",
    "msi",
    "msix",
    "msixbundle",
    "pkg",
    "rpm",
    // Imagens de disco
    "bin",
    "img",
    "iso",
    "vhd",
    "vhdx",
    // Vídeo
    "3gp",
    "avi",
    "flv",
    "m4v",
    "mkv",
    "mov",
    "mp4",
    "mpeg",
    "mpg",
    "ts",
    "webm",
    "wmv",
    // Áudio
    "aac",
    "flac",
    "m4a",
    "mp3",
    "ogg",
    "opus",
    "wav",
    "wma",
    // Documentos
    "doc",
    "docx",
    "epub",
    "mobi",
    "odt",
    "pdf",
    "ppt",
    "pptx",
    "xls",
    "xlsx",
];

/// Um link copiado que vale oferecer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// URL normalizada (a mesma forma que o banco guarda).
    pub url: String,
    /// Nome provável do arquivo ou, para vídeo, de que site ele é.
    pub file_name: String,
    /// Página de um site de vídeo conhecido (não um arquivo).
    pub video: bool,
}

/// O texto copiado é um único link HTTP/HTTPS para um arquivo conhecido ou
/// para a página de um vídeo?
pub fn offer_for(text: &str) -> Option<Offer> {
    if text.len() > MAX_TEXT_LEN {
        return None;
    }
    // Aceita o link entre aspas ou <> (comum ao copiar de e-mails e chats).
    let text = text
        .trim()
        .trim_matches(|c: char| matches!(c, '"' | '\'' | '<' | '>'))
        .trim();
    if text.is_empty() || text.contains(char::is_whitespace) {
        return None;
    }
    let url = Url::parse(text).ok()?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return None;
    }
    if video::is_video_page(&url) || video::is_social_post(&url) {
        return Some(Offer {
            file_name: video::placeholder_name(&url),
            url: url.to_string(),
            video: true,
        });
    }
    let file_name = http::filename_from_url(&url)?;
    let ext = file_name.rsplit_once('.')?.1.to_ascii_lowercase();
    if !EXTENSIONS.contains(&ext.as_str()) {
        return None;
    }
    Some(Offer {
        url: url.to_string(),
        file_name,
        video: false,
    })
}

/// Últimos links oferecidos, para não oferecer o mesmo de novo (copiar o
/// mesmo link várias vezes, ou programas que regravam a área de transferência).
#[derive(Debug)]
pub struct Recent {
    urls: VecDeque<String>,
    cap: usize,
}

impl Default for Recent {
    fn default() -> Self {
        Self::with_capacity(64)
    }
}

impl Recent {
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            urls: VecDeque::with_capacity(cap),
            cap: cap.max(1),
        }
    }

    /// Registra `url`; devolve `false` se ela já estava entre as recentes.
    pub fn insert(&mut self, url: &str) -> bool {
        if self.urls.iter().any(|u| u == url) {
            return false;
        }
        if self.urls.len() == self.cap {
            self.urls.pop_front();
        }
        self.urls.push_back(url.to_owned());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_file_links() {
        let o = offer_for("https://example.com/pub/setup.EXE").unwrap();
        assert_eq!(o.url, "https://example.com/pub/setup.EXE");
        assert_eq!(o.file_name, "setup.EXE");
        // Espaços, quebra de linha, aspas e <>.
        assert!(offer_for("  https://ex.com/a.zip\r\n").is_some());
        assert!(offer_for("\"https://ex.com/a.zip\"").is_some());
        assert!(offer_for("<https://ex.com/a.zip>").is_some());
        // Query e fragmento não atrapalham.
        let o = offer_for("http://ex.com/v/Meu%20Video.mp4?token=abc#t=1").unwrap();
        assert_eq!(o.file_name, "Meu Video.mp4");
        assert!(!o.video);
        let o = offer_for("https://www.youtube.com/watch?v=abc").unwrap();
        assert!(o.video);
        assert_eq!(o.file_name, "Vídeo de youtube.com");
        for post in [
            "https://x.com/alguem/status/123?s=20",
            "https://br.pinterest.com/pin/123/",
            "https://pin.it/abc",
            "https://www.instagram.com/p/abc/",
        ] {
            let o = offer_for(post).unwrap();
            assert!(o.video && o.file_name.starts_with("Post de "), "{o:?}");
        }
    }

    #[test]
    fn rejects_everything_else() {
        for t in [
            "",
            "texto qualquer",
            "https://example.com/",
            "https://example.com/pagina.html",
            "https://example.com/foto.jpg",
            "https://example.com/download?file=a.zip",
            "ftp://example.com/a.zip",
            "file:///C:/a.zip",
            "C:\\Users\\a.zip",
            "veja https://ex.com/a.zip",
            "https://ex.com/a.zip\nhttps://ex.com/b.zip",
            "https://ex.com/zip",
            "https://x.com/alguem",
        ] {
            assert_eq!(offer_for(t), None, "{t:?}");
        }
        let long = format!("https://ex.com/{}.zip", "a".repeat(MAX_TEXT_LEN));
        assert_eq!(offer_for(&long), None);
    }

    #[test]
    fn recent_forgets_oldest() {
        let mut r = Recent::with_capacity(2);
        assert!(r.insert("a"));
        assert!(!r.insert("a"));
        assert!(r.insert("b"));
        assert!(r.insert("c"));
        assert!(r.insert("a"), "o mais antigo saiu da lista");
        assert!(!r.insert("c"));
    }
}
