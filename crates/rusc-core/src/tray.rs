//! Ícone na bandeja do Windows (área de notificação).
//!
//! Roda na thread principal com um laço de mensagens Win32 mínimo: o ícone
//! não usa janela visível nem motor gráfico, então o custo em RAM é pequeno.
//!
//! Menu: Abrir janela · Pausar tudo · Retomar tudo · Iniciar com o Windows · Sair.
//! Clique duplo no ícone abre a janela.

// Chamadas diretas à API do Windows (laço de mensagens e foco de janela).
#![allow(unsafe_code)]

use anyhow::{Context, Result};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, DispatchMessageW, GetMessageW, MSG, PostThreadMessageW,
    TranslateMessage, WM_NULL, WM_QUIT,
};

use crate::autostart;
use rusc_i18n::t;

/// O que cada item do menu faz. Implementado em `main.rs`.
pub trait Actions {
    fn open_window(&self);
    fn pause_all(&self);
    fn resume_all(&self);
    /// Pede o encerramento. O laço termina quando [`TrayHandle::quit`] for chamado.
    fn quit(&self);
}

/// Fala com o laço da bandeja a partir de outra thread.
#[derive(Clone, Copy)]
pub struct TrayHandle(u32);

impl TrayHandle {
    /// Encerra o laço.
    pub fn quit(self) {
        self.post(WM_QUIT);
    }

    /// Acorda o laço, que confere se o idioma mudou.
    pub fn refresh(self) {
        self.post(WM_NULL);
    }

    fn post(self, message: u32) {
        // SAFETY: só envia uma mensagem para a fila da thread da bandeja;
        // se a thread já tiver saído, a chamada apenas falha.
        unsafe {
            PostThreadMessageW(self.0, message, 0, 0);
        }
    }
}

/// Deixa o processo que vamos acordar (a janela) vir para a frente.
/// Só funciona porque o usuário acabou de interagir com o nosso ícone.
pub fn allow_foreground() {
    // SAFETY: função sem ponteiros; falhar não tem efeito colateral.
    unsafe {
        AllowSetForegroundWindow(ASFW_ANY);
    }
}

/// Cria o ícone e roda o laço de mensagens até [`TrayHandle::quit`].
/// `ready` recebe o handle assim que o ícone estiver na bandeja.
pub fn run(actions: &dyn Actions, ready: impl FnOnce(TrayHandle)) -> Result<()> {
    let open = MenuItem::new(t!("Abrir janela"), true, None);
    let pause = MenuItem::new(t!("Pausar tudo"), true, None);
    let resume = MenuItem::new(t!("Retomar tudo"), true, None);
    let autostart_item = CheckMenuItem::new(
        t!("Iniciar com o Windows"),
        true,
        autostart::is_enabled(),
        None,
    );
    let quit = MenuItem::new(t!("Sair"), true, None);
    let mut language = rusc_i18n::generation();
    let menu = Menu::new();
    menu.append_items(&[
        &open,
        &PredefinedMenuItem::separator(),
        &pause,
        &resume,
        &PredefinedMenuItem::separator(),
        &autostart_item,
        &PredefinedMenuItem::separator(),
        &quit,
    ])
    .context("falha ao montar o menu da bandeja")?;

    let icon = Icon::from_rgba(rusc_core::icon::rgba(32), 32, 32).context("ícone inválido")?;
    let _tray = TrayIconBuilder::new()
        .with_tooltip("Rusc Downloader")
        .with_icon(icon)
        .with_menu(Box::new(menu))
        // Clique simples não faz nada; o menu abre no botão direito e o
        // clique duplo abre a janela (padrão do Windows).
        .with_menu_on_left_click(false)
        .build()
        .context("falha ao criar o ícone na bandeja")?;

    // SAFETY: função sem argumentos.
    ready(TrayHandle(unsafe { GetCurrentThreadId() }));

    let menu_events = MenuEvent::receiver();
    let tray_events = TrayIconEvent::receiver();
    // SAFETY: `MSG` é uma struct C simples; zero é um valor válido.
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    loop {
        // SAFETY: `msg` é válido e exclusivo; HWND nulo = mensagens da thread.
        let r = unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) };
        if r == 0 || r == -1 {
            break; // WM_QUIT (ou erro)
        }
        // SAFETY: `msg` acabou de ser preenchida por `GetMessageW`.
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if language != rusc_i18n::generation() {
            language = rusc_i18n::generation();
            open.set_text(t!("Abrir janela"));
            pause.set_text(t!("Pausar tudo"));
            resume.set_text(t!("Retomar tudo"));
            autostart_item.set_text(t!("Iniciar com o Windows"));
            quit.set_text(t!("Sair"));
        }

        while let Ok(ev) = tray_events.try_recv() {
            if let TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } = ev
            {
                actions.open_window();
            }
        }
        while let Ok(ev) = menu_events.try_recv() {
            let id = ev.id();
            if id == open.id() {
                actions.open_window();
            } else if id == pause.id() {
                actions.pause_all();
            } else if id == resume.id() {
                actions.resume_all();
            } else if id == autostart_item.id() {
                // O menu já inverteu a marca; grava e desfaz se falhar.
                let want = autostart_item.is_checked();
                if let Err(e) = autostart::set_enabled(want) {
                    tracing::warn!("não foi possível alterar o início automático: {e:#}");
                    autostart_item.set_checked(!want);
                }
            } else if id == quit.id() {
                actions.quit();
            }
        }
    }
    Ok(())
}
