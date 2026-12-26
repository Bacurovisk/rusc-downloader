//! Vídeo na janela: qualidades dos seletores e a faixa dos componentes.

use crate::{MainWindow, format};
use rusc_i18n::t;
use rusc_ipc::{DownloadInfo, DownloadStatus, ToolProgress, ToolsInfo, UpdateCheck, VideoQuality};

/// Seletor ao adicionar: 0 = automático/padrão, 1 em diante = [`VideoQuality::ALL`].
pub fn quality_of_mode(mode: i32) -> Option<VideoQuality> {
    let i = usize::try_from(mode).ok()?.checked_sub(1)?;
    VideoQuality::ALL.get(i).copied()
}

/// Posição no seletor da qualidade padrão.
pub fn index_of(q: VideoQuality) -> i32 {
    VideoQuality::ALL
        .iter()
        .position(|&x| x == q)
        .and_then(|i| i32::try_from(i).ok())
        .unwrap_or(0)
}

/// Vídeo parado na fila (talvez por falta dos componentes).
pub fn is_waiting(d: &DownloadInfo) -> bool {
    d.video.is_some() && d.status == DownloadStatus::Queued
}

/// Preenche a faixa. `needed`: há vídeo esperando e o usuário não a dispensou;
/// `news`: há versões novas que ele não dispensou.
pub fn show_tools(w: &MainWindow, t: &ToolsInfo, needed: bool, news: bool) {
    let is_update = t.missing.is_empty();
    w.set_tools_update(is_update);
    w.set_tools_checking(t.check == UpdateCheck::Checking);
    w.set_tools_installing(t.installing.is_some());
    w.set_ytdlp_text(version_text(t).into());
    let (title, detail) = texts(t);
    w.set_tools_title(title.into());
    w.set_tools_detail(detail.into());
    w.set_tools_progress(fraction(t.installing.as_ref()));
    let offer = if is_update {
        news && !t.updates.is_empty()
    } else {
        needed
    };
    w.set_tools_visible(t.installing.is_some() || offer);
}

/// Andamento para a barra (0 enquanto não se sabe o total).
pub fn fraction(p: Option<&ToolProgress>) -> f32 {
    match p {
        Some(p) if p.total > 0 => (p.downloaded as f64 / p.total as f64) as f32,
        _ => 0.0,
    }
}

/// Rodapé: versão do yt-dlp e resultado da última verificação.
fn version_text(t: &ToolsInfo) -> String {
    if t.missing.iter().any(|m| m == "yt-dlp") {
        return String::new();
    }
    let text = match &t.ytdlp_version {
        Some(v) => format!("yt-dlp {v}"),
        None => "yt-dlp".to_owned(),
    };
    if t.installing.is_some() {
        return text;
    }
    let state = match t.check {
        UpdateCheck::Never => return text,
        UpdateCheck::Checking => t!("procurando atualizações..."),
        UpdateCheck::Failed => t!("não foi possível verificar"),
        UpdateCheck::Done if t.updates.is_empty() => t!("versão mais recente"),
        UpdateCheck::Done => t!("há atualização"),
    };
    format!("{text} · {state}")
}

/// Título e detalhe da faixa.
fn texts(t: &ToolsInfo) -> (String, String) {
    if let Some(p) = &t.installing {
        let detail = if p.total == 0 {
            t!("Conectando ao GitHub...")
        } else if p.downloaded >= p.total {
            t!("Conferindo e extraindo...")
        } else {
            t!(
                "{done} de {total}",
                done = format::bytes(p.downloaded),
                total = format::bytes(p.total)
            )
        };
        return (t!("Instalando {name}", name = p.name), detail);
    }
    if t.missing.is_empty() {
        let list: Vec<String> = t
            .updates
            .iter()
            .map(|u| {
                t!(
                    "{name} {latest} (você tem a {current})",
                    name = u.name,
                    latest = u.latest,
                    current = u.current
                )
            })
            .collect();
        let detail = match &t.error {
            Some(e) => t!("Não deu certo: {e}", e),
            None => t!("Os sites de vídeo mudam sempre; a versão nova evita falhas"),
        };
        return (t!("Versão nova: {list}", list = list.join(", ")), detail);
    }
    let title = t!(
        "Para baixar vídeos, falta: {list}",
        list = t.missing.join(", ")
    );
    let detail = match &t.error {
        Some(e) => t!("Não deu certo: {e}", e),
        None => t!(
            "Cerca de {size}, uma vez só, das páginas oficiais no GitHub",
            size = format::bytes(t.download_size)
        ),
    };
    (title, detail)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusc_ipc::ToolUpdate;

    #[test]
    fn selectors() {
        assert_eq!(quality_of_mode(0), None);
        assert_eq!(quality_of_mode(-1), None);
        assert_eq!(quality_of_mode(6), None);
        for q in VideoQuality::ALL {
            assert_eq!(quality_of_mode(index_of(q) + 1), Some(q));
        }
    }

    #[test]
    fn update_texts() {
        let mut t = ToolsInfo {
            ytdlp_version: Some("2026.12.12".into()),
            check: UpdateCheck::Done,
            ..Default::default()
        };
        assert_eq!(version_text(&t), "yt-dlp 2026.12.12 · versão mais recente");
        t.updates.push(ToolUpdate {
            name: "yt-dlp".into(),
            current: "2026.12.12".into(),
            latest: "2026.12.20".into(),
        });
        assert_eq!(version_text(&t), "yt-dlp 2026.12.12 · há atualização");
        assert_eq!(
            texts(&t).0,
            "Versão nova: yt-dlp 2026.12.20 (você tem a 2026.12.12)"
        );
        t.error = Some("pause os vídeos".into());
        assert_eq!(texts(&t).1, "Não deu certo: pause os vídeos");
        t.missing.push("yt-dlp".into());
        assert_eq!(version_text(&t), "");
    }

    #[test]
    fn banner_texts() {
        let mut t = ToolsInfo {
            missing: vec!["ffmpeg".into(), "Deno".into()],
            download_size: 131 * 1024 * 1024,
            ..Default::default()
        };
        let (title, detail) = texts(&t);
        assert_eq!(title, "Para baixar vídeos, falta: ffmpeg, Deno");
        assert!(detail.starts_with("Cerca de 131,0 MB"));
        t.error = Some("sem rede".into());
        assert_eq!(texts(&t).1, "Não deu certo: sem rede");
        t.installing = Some(ToolProgress {
            name: "ffmpeg".into(),
            downloaded: 1024,
            total: 2048,
        });
        assert_eq!(
            texts(&t),
            ("Instalando ffmpeg".into(), "1,0 KB de 2,0 KB".into())
        );
    }
}
