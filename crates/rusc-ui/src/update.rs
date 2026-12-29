//! Versão nova do próprio Rusc: a faixa e a linha das configurações.

use crate::{MainWindow, format, video};
use rusc_i18n::t;
use rusc_ipc::{AppUpdate, UpdateCheck};
use std::cell::RefCell;

/// Onde baixar à mão (zip, Scoop).
pub const PAGE: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases/latest");

thread_local! {
    /// Última situação recebida do núcleo.
    static LAST: RefCell<AppUpdate> = RefCell::default();
    /// Versão que o usuário dispensou com "Agora não".
    static DISMISSED: RefCell<Option<String>> = const { RefCell::new(None) };
}

pub fn set(w: &MainWindow, u: AppUpdate) {
    LAST.set(u);
    refresh(w);
}

pub fn dismiss(w: &MainWindow) {
    DISMISSED.set(LAST.with_borrow(|u| u.latest.clone()));
    refresh(w);
}

/// O usuário mandou procurar: volta a mostrar o que ele tinha dispensado.
pub fn forget_dismissal(w: &MainWindow) {
    DISMISSED.set(None);
    refresh(w);
}

pub fn refresh(w: &MainWindow) {
    LAST.with_borrow(|u| {
        let (title, detail) = texts(u);
        w.set_app_title(title.into());
        w.set_app_detail(detail.into());
        w.set_app_version_text(version_text(u).into());
        w.set_app_checking(u.check == UpdateCheck::Checking);
        w.set_app_installing(u.installing.is_some());
        w.set_app_progress(video::fraction(u.installing.as_ref()));
        w.set_app_can_install(u.can_install);
        let news = u.latest.is_some() && DISMISSED.with_borrow(|d| *d != u.latest);
        w.set_app_visible(u.installing.is_some() || news);
    });
}

/// Configurações: versão em uso e resultado da última verificação.
fn version_text(u: &AppUpdate) -> String {
    if rusc_ipc::app::is_packaged() {
        let state = t!("atualizado pela Microsoft Store");
        return t!("versão {version} · {state}", version = u.current, state);
    }
    let state = match (u.check, &u.latest) {
        (UpdateCheck::Checking, _) => t!("procurando atualizações..."),
        (UpdateCheck::Failed, _) => t!("não foi possível verificar"),
        (_, Some(v)) => t!("há a {version}", version = v),
        (UpdateCheck::Done, None) => t!("versão mais recente"),
        (UpdateCheck::Never, None) => return t!("versão {version}", version = u.current),
    };
    t!("versão {version} · {state}", version = u.current, state)
}

/// Título e detalhe da faixa.
fn texts(u: &AppUpdate) -> (String, String) {
    if let Some(p) = &u.installing {
        let detail = if p.total == 0 {
            t!("Conectando ao GitHub...")
        } else if p.downloaded >= p.total {
            t!("Abrindo o instalador; o Rusc fecha e volta sozinho")
        } else {
            t!(
                "{done} de {total}",
                done = format::bytes(p.downloaded),
                total = format::bytes(p.total)
            )
        };
        return (t!("Baixando o {name}", name = p.name), detail);
    }
    let latest = u.latest.as_deref().unwrap_or_default();
    let title = t!(
        "Versão nova: Rusc Downloader {latest} (você tem a {current})",
        latest,
        current = u.current
    );
    let detail = match &u.error {
        Some(e) => t!("Não deu certo: {e}", e),
        None if u.can_install => {
            t!("O Rusc salva o progresso dos downloads, fecha, é atualizado e volta sozinho")
        }
        None => t!("Baixe o zip novo na página ou, no Scoop, use: scoop update rusc-downloader"),
    };
    (title, detail)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusc_ipc::ToolProgress;

    #[test]
    fn page_is_in_the_repository() {
        assert_eq!(
            PAGE,
            "https://github.com/Bacurovisk/rusc-downloader/releases/latest"
        );
    }

    #[test]
    fn update_texts() {
        let mut u = AppUpdate {
            current: "0.1.0".into(),
            can_install: true,
            ..Default::default()
        };
        assert_eq!(version_text(&u), "versão 0.1.0");
        u.check = UpdateCheck::Done;
        assert_eq!(version_text(&u), "versão 0.1.0 · versão mais recente");
        u.latest = Some("0.2.0".into());
        assert_eq!(version_text(&u), "versão 0.1.0 · há a 0.2.0");
        let (title, detail) = texts(&u);
        assert_eq!(
            title,
            "Versão nova: Rusc Downloader 0.2.0 (você tem a 0.1.0)"
        );
        assert!(detail.contains("volta sozinho"));
        u.error = Some("sem rede".into());
        assert_eq!(texts(&u).1, "Não deu certo: sem rede");
        u.error = None;
        u.can_install = false;
        assert!(texts(&u).1.contains("scoop update"));
        u.installing = Some(ToolProgress {
            name: "Rusc Downloader 0.2.0".into(),
            downloaded: 1024,
            total: 2048,
        });
        assert_eq!(
            texts(&u),
            (
                "Baixando o Rusc Downloader 0.2.0".into(),
                "1,0 KB de 2,0 KB".into()
            )
        );
    }
}
