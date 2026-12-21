//! Escuta a área de transferência do Windows sem polling.
//!
//! Uma thread própria cria uma janela invisível só de mensagens
//! (`HWND_MESSAGE`) e se registra com `AddClipboardFormatListener`: o Windows
//! manda `WM_CLIPBOARDUPDATE` a cada cópia e, fora isso, a thread fica parada
//! em `GetMessageW` (sem CPU). O texto só é lido quando a opção está ligada.

// Chamadas diretas à API do Windows (janela de mensagens e área de transferência).
#![allow(unsafe_code)]

use anyhow::{Result, bail};
use std::cell::RefCell;
use std::sync::mpsc;
use windows_sys::Win32::Foundation::{HGLOBAL, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, GetClipboardData, IsClipboardFormatAvailable,
    OpenClipboard, RegisterClipboardFormatW,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, HWND_MESSAGE, MSG,
    RegisterClassW, WM_CLIPBOARDUPDATE, WNDCLASSW,
};

use rusc_core::clipboard::MAX_TEXT_LEN;

/// O que fazer a cada cópia. `enabled` é consultado antes de ler o texto.
pub trait Handler: Send + 'static {
    fn enabled(&self) -> bool;
    fn text_copied(&self, text: &str);
}

thread_local! {
    /// Handler da thread da área de transferência (a `wndproc` não recebe contexto).
    static HANDLER: RefCell<Option<Box<dyn Handler>>> = const { RefCell::new(None) };
}

/// Inicia a thread que escuta a área de transferência. Retorna depois que o
/// registro deu certo (ou com o erro).
pub fn start(handler: impl Handler) -> Result<()> {
    let (tx, rx) = mpsc::channel::<Result<()>>();
    std::thread::Builder::new()
        .name("clipboard".into())
        .spawn(move || {
            HANDLER.with_borrow_mut(|h| *h = Some(Box::new(handler)));
            match create_listener() {
                Ok(()) => {
                    let _ = tx.send(Ok(()));
                    message_loop();
                }
                Err(e) => {
                    let _ = tx.send(Err(e));
                }
            }
        })?;
    rx.recv()?
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn create_listener() -> Result<()> {
    let class = wide("RuscClipboardListener");
    // SAFETY: argumento nulo = módulo do próprio executável.
    let instance = unsafe { GetModuleHandleW(std::ptr::null()) };
    let wc = WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: instance,
        lpszClassName: class.as_ptr(),
        // SAFETY: os demais campos são ponteiros/handles opcionais; zero = nenhum.
        ..unsafe { std::mem::zeroed() }
    };
    // SAFETY: `wc` aponta para `class`, que vive até o fim da função; a
    // classe copia o nome ao registrar.
    if unsafe { RegisterClassW(&wc) } == 0 {
        bail!("falha ao registrar a classe da janela da área de transferência");
    }
    // SAFETY: classe registrada acima; HWND_MESSAGE = janela só de mensagens.
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            std::ptr::null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        )
    };
    if hwnd.is_null() {
        bail!("falha ao criar a janela da área de transferência");
    }
    // SAFETY: `hwnd` é a janela criada acima, nesta thread.
    if unsafe { AddClipboardFormatListener(hwnd) } == 0 {
        bail!("AddClipboardFormatListener falhou");
    }
    Ok(())
}

fn message_loop() {
    // SAFETY: `MSG` é uma struct C simples; zero é um valor válido.
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    loop {
        // SAFETY: `msg` é válido e exclusivo; HWND nulo = todas as janelas da thread.
        let r = unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) };
        if r == 0 || r == -1 {
            break;
        }
        // SAFETY: `msg` acabou de ser preenchida por `GetMessageW`.
        unsafe {
            DispatchMessageW(&msg);
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_CLIPBOARDUPDATE {
        HANDLER.with_borrow(|h| {
            let Some(h) = h.as_ref().filter(|h| h.enabled()) else {
                return;
            };
            if let Some(text) = read_text() {
                h.text_copied(&text);
            }
        });
        return 0;
    }
    // SAFETY: repassa a mensagem recebida, com os mesmos argumentos.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Lê o texto da área de transferência, se houver um texto curto.
///
/// Respeita o formato que gerenciadores de senha usam para pedir que
/// monitores ignorem o conteúdo copiado.
fn read_text() -> Option<String> {
    let private = wide("ExcludeClipboardContentFromMonitorProcessing");
    // SAFETY: string terminada em zero; registrar um formato já registrado só devolve o id.
    let exclude = unsafe { RegisterClipboardFormatW(private.as_ptr()) };
    // SAFETY: funções sem ponteiros.
    unsafe {
        if exclude != 0 && IsClipboardFormatAvailable(exclude) != 0 {
            return None;
        }
        if IsClipboardFormatAvailable(u32::from(CF_UNICODETEXT)) == 0 {
            return None;
        }
    }
    // Quem copiou pode ainda estar com a área de transferência aberta.
    let mut opened = false;
    for _ in 0..5 {
        // SAFETY: HWND nulo = abre para esta tarefa.
        if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
            opened = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    if !opened {
        return None;
    }
    let text = read_open_clipboard();
    // SAFETY: a área de transferência foi aberta acima por esta thread.
    unsafe {
        CloseClipboard();
    }
    text
}

/// Copia o `CF_UNICODETEXT` (área de transferência já aberta).
fn read_open_clipboard() -> Option<String> {
    // SAFETY: área de transferência aberta; o handle pertence a ela e só é
    // usado até `CloseClipboard`.
    let handle = unsafe { GetClipboardData(u32::from(CF_UNICODETEXT)) } as HGLOBAL;
    if handle.is_null() {
        return None;
    }
    // SAFETY: `handle` é um HGLOBAL válido de CF_UNICODETEXT.
    let bytes = unsafe { GlobalSize(handle) };
    // Texto longo não é um link só: nem copia.
    let max_units = (bytes / 2).min(MAX_TEXT_LEN + 1);
    if max_units == 0 {
        return None;
    }
    // SAFETY: idem; trava o bloco para leitura.
    let ptr = unsafe { GlobalLock(handle) }.cast::<u16>();
    if ptr.is_null() {
        return None;
    }
    // SAFETY: `ptr` aponta para pelo menos `bytes` bytes; lemos no máximo
    // `max_units` u16 (≤ bytes / 2), parando no terminador.
    let units = unsafe { std::slice::from_raw_parts(ptr, max_units) };
    let len = units.iter().position(|&c| c == 0).unwrap_or(units.len());
    let text = String::from_utf16_lossy(&units[..len]);
    // SAFETY: desfaz o `GlobalLock` acima.
    unsafe {
        GlobalUnlock(handle);
    }
    Some(text)
}
