//! Idioma da janela: a escolha nas configurações e a troca dos textos com ela aberta.

use crate::{MainWindow, T, VIEW, finish, format, plugins, rules, update};
use rusc_i18n::{fill, t, tr};
use rusc_ipc::{Request, SettingsPatch};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::cell::{Cell, RefCell};

thread_local! {
    /// Escolha do usuário (vazio = o idioma do Windows).
    static CHOICE: RefCell<String> = const { RefCell::new(String::new()) };
    /// Códigos na ordem do seletor, sem a primeira opção.
    static CODES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static REVISION: Cell<i32> = const { Cell::new(0) };
}

/// Liga os textos da janela às traduções. Começa no idioma do Windows, até o
/// núcleo dizer qual o usuário escolheu.
pub fn init(w: &MainWindow) {
    let texts = w.global::<T>();
    texts.on_translate(|text, _| tr(&text).into());
    texts.on_translate_with(|text, value, _| fill(&tr(&text), &[("x", &value)]).into());
    reload(w);
}

/// Escolha guardada no núcleo.
pub fn set(w: &MainWindow, code: &str) {
    if CHOICE.with_borrow(|c| c != code) {
        CHOICE.set(code.to_owned());
        reload(w);
    }
}

/// O usuário escolheu no seletor. O núcleo guarda e também passa a usar.
pub fn select(w: &MainWindow, index: i32) -> Request {
    let code = usize::try_from(index)
        .ok()
        .and_then(|i| i.checked_sub(1))
        .and_then(|i| CODES.with_borrow(|c| c.get(i).cloned()))
        .unwrap_or_default();
    CHOICE.set(code);
    reload(w);
    request()
}

/// As configurações foram abertas: relê os idiomas que o usuário criou ou
/// corrigiu.
pub fn settings_opened(w: &MainWindow) -> Option<Request> {
    rusc_i18n::has_user_files().then(|| {
        reload(w);
        request()
    })
}

fn request() -> Request {
    Request::SetSettings(SettingsPatch {
        language: Some(CHOICE.with_borrow(Clone::clone)),
        ..Default::default()
    })
}

/// Relê o idioma escolhido e refaz todos os textos da janela.
fn reload(w: &MainWindow) {
    let choice = CHOICE.with_borrow(Clone::clone);
    rusc_i18n::set_language(&choice);
    REVISION.set(REVISION.get() + 1);
    w.global::<T>().set_rev(REVISION.get());

    let languages = rusc_i18n::languages();
    let mut choices = vec![SharedString::from(t!("Automático"))];
    choices.extend(languages.iter().map(|(_, name)| name.into()));
    let index = languages
        .iter()
        .position(|(code, _)| *code == choice)
        .map_or(0, |i| i + 1);
    CODES.set(languages.into_iter().map(|(code, _)| code).collect());
    w.set_language_choices(ModelRc::new(VecModel::from(choices)));
    w.set_language_index(i32::try_from(index).unwrap_or(0));
    w.set_date_example(format::date_order().join("21", "10", None).into());

    VIEW.with_borrow_mut(|v| {
        v.relabel(w);
        rules::refresh(w, &v.queues);
    });
    plugins::refresh(w);
    update::refresh(w);
    finish::refresh(w);
}
