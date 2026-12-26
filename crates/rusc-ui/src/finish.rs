//! Ação ao terminar uma fila: a faixa com a contagem regressiva ou o erro.

use crate::{MainWindow, queues::queue_name};
use rusc_i18n::t;
use rusc_ipc::{FinishAction, FinishInfo};
use std::cell::RefCell;

/// "desligar o PC". Mesma ordem de [`FinishAction::ALL`] no painel da fila.
pub fn verb(a: FinishAction) -> String {
    match a {
        FinishAction::Nothing => t!("não fazer nada"),
        FinishAction::Sleep => t!("suspender o PC"),
        FinishAction::Hibernate => t!("hibernar o PC"),
        FinishAction::Shutdown => t!("desligar o PC"),
    }
}

thread_local! {
    /// Última situação recebida do núcleo.
    static LAST: RefCell<FinishInfo> = RefCell::default();
}

/// O idioma mudou.
pub fn refresh(w: &MainWindow) {
    let last = LAST.with_borrow(Clone::clone);
    set(w, &last);
}

pub fn set(w: &MainWindow, f: &FinishInfo) {
    LAST.set(f.clone());
    let was_counting = w.get_finish_counting();
    let counting = f.countdown.is_some();
    let (title, detail) = texts(f);
    w.set_finish_title(title.into());
    w.set_finish_detail(detail.into());
    w.set_finish_counting(counting);
    if counting != was_counting {
        // Por cima dos outros programas só enquanto dá tempo de cancelar.
        keep_on_top(w, counting);
        if counting {
            crate::show_without_focus(w);
        }
    }
}

fn keep_on_top(w: &MainWindow, on: bool) {
    use slint::ComponentHandle;
    use slint::winit_030::{WinitWindowAccessor, winit::window::WindowLevel};
    w.window().with_winit_window(|win| {
        win.set_window_level(if on {
            WindowLevel::AlwaysOnTop
        } else {
            WindowLevel::Normal
        });
    });
}

/// Título e detalhe da faixa (título vazio = sem faixa).
fn texts(f: &FinishInfo) -> (String, String) {
    if let Some(c) = &f.countdown {
        let action = match c.action {
            FinishAction::Nothing => t!("nada muda"),
            FinishAction::Sleep => t!("o PC vai ser suspenso"),
            FinishAction::Hibernate => t!("o PC vai hibernar"),
            FinishAction::Shutdown => t!("o PC vai desligar"),
        };
        return (
            t!(
                "Fila \"{queue}\" terminou: {action} em {seconds} s",
                queue = queue_name(c.queue_id, &c.queue),
                action,
                seconds = c.seconds
            ),
            t!("Salve o que estiver aberto ou cancele. Fechar esta janela também cancela."),
        );
    }
    match &f.error {
        Some((action, reason)) => (
            t!("Não foi possível {action}", action = verb(*action)),
            reason.clone(),
        ),
        None => Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusc_ipc::FinishCountdown;

    #[test]
    fn banner_texts() {
        let mut f = FinishInfo::default();
        assert_eq!(texts(&f).0, "");
        f.error = Some((FinishAction::Hibernate, "motivo".into()));
        assert_eq!(
            texts(&f),
            (
                "Não foi possível hibernar o PC".to_owned(),
                "motivo".to_owned()
            )
        );
        f.countdown = Some(FinishCountdown {
            queue_id: 2,
            queue: "Noite".into(),
            action: FinishAction::Shutdown,
            seconds: 42,
        });
        assert_eq!(
            texts(&f).0,
            "Fila \"Noite\" terminou: o PC vai desligar em 42 s"
        );
    }
}
