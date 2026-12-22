//! Ação ao terminar uma fila: a faixa com a contagem regressiva ou o erro.

use crate::MainWindow;
use rusc_ipc::{FinishAction, FinishInfo};

/// "desligar o PC". Mesma ordem de [`FinishAction::ALL`] no painel da fila.
pub fn verb(a: FinishAction) -> &'static str {
    match a {
        FinishAction::Nothing => "não fazer nada",
        FinishAction::Sleep => "suspender o PC",
        FinishAction::Hibernate => "hibernar o PC",
        FinishAction::Shutdown => "desligar o PC",
    }
}

pub fn set(w: &MainWindow, f: &FinishInfo) {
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
            FinishAction::Nothing => "nada muda",
            FinishAction::Sleep => "o PC vai ser suspenso",
            FinishAction::Hibernate => "o PC vai hibernar",
            FinishAction::Shutdown => "o PC vai desligar",
        };
        return (
            format!("Fila \"{}\" terminou: {action} em {} s", c.queue, c.seconds),
            "Salve o que estiver aberto ou cancele. Fechar esta janela também cancela.".to_owned(),
        );
    }
    match &f.error {
        Some((action, reason)) => (
            format!("Não foi possível {}", verb(*action)),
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
