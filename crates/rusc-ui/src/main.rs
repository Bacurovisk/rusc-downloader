//! Janela do Rusc Downloader. É apenas um cliente do núcleo: pode ser
//! fechada a qualquer momento sem afetar os downloads.
//!
//! Se o núcleo não estiver rodando, a janela o inicia em segundo plano
//! (`rusc-core.exe` na mesma pasta do executável).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

slint::include_modules!();

mod finish;
mod format;
mod language;
mod missing;
mod plugins;
mod queues;
mod rules;
mod search;
mod update;
mod video;

use queues::View;
use rusc_i18n::t;
use rusc_ipc::{
    AddDownload, AppUpdate, DownloadId, DownloadInfo, DownloadStatus, Event, FinishInfo, MoveTo,
    PROTOCOL_VERSION, PluginInfo, QueueId, QueueInfo, Request, RequestEnvelope, ResponseData, Rule,
    ScanState, ServerMessage, Settings, SettingsPatch, ToolsInfo, read_message, transport,
    write_message,
};
use slint::{ModelRc, Weak};
use std::cell::RefCell;
use std::time::Duration;
use tokio::sync::mpsc;

/// Mudanças que a thread de IPC pede para a thread da interface aplicar.
enum UiUpdate {
    Replace(Vec<DownloadInfo>),
    Upsert(DownloadInfo),
    Remove(DownloadId),
    Settings(Settings),
    Queues(Vec<QueueInfo>),
    QueueUpsert(QueueInfo),
    QueueRemoved(QueueId),
    Rules(Vec<Rule>),
    /// Plugins, e se é a resposta a um pedido desta janela.
    Plugins(Vec<PluginInfo>, bool),
    PluginPreview(PluginInfo),
    Status(String),
    /// Erro: some sozinho do rodapé.
    Error(String),
    /// Trazer a janela para a frente (pedido do ícone na bandeja).
    Show,
    /// Link copiado para oferecer (URL, nome do arquivo, é vídeo).
    Offer(String, String, bool),
    Tools(ToolsInfo),
    AppUpdate(AppUpdate),
    /// Contagem regressiva ou erro da ação ao terminar uma fila.
    Finish(FinishInfo),
    /// Antivírus que está no lugar do Defender (se houver).
    Antivirus(Option<String>),
}

thread_local! {
    /// Estado da lista (só na thread da interface).
    static VIEW: RefCell<View> = RefCell::new(View::default());
    /// Ligado enquanto há limites editados que ainda não foram enviados.
    static LIMITS_TIMER: slint::Timer = slint::Timer::default();
}

/// Espera depois da última mudança nos limites, para "500" não passar por 5 e 50.
const LIMITS_DELAY: Duration = Duration::from_millis(600);

/// Pedido com os limites que estão na tela de configurações.
fn limits_request(w: &MainWindow) -> Request {
    Request::SetSettings(SettingsPatch {
        speed_limit: Some(u64::try_from(w.get_speed_limit_kib()).unwrap_or(0) * 1024),
        max_total: Some(u32::try_from(w.get_max_total()).unwrap_or(0)),
        ..Default::default()
    })
}

fn main() -> anyhow::Result<()> {
    let window = MainWindow::new()?;
    language::init(&window);
    VIEW.with_borrow(|v| {
        window.set_downloads(ModelRc::from(v.model.clone()));
        window.set_queues(ModelRc::from(v.queue_items.clone()));
        window.set_queue_choices(ModelRc::from(v.queue_choices.clone()));
        window.set_month_choices(ModelRc::from(v.month_choices.clone()));
    });
    VIEW.with_borrow(|v| v.refresh_queue_bar(&window));

    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel::<Request>();

    {
        let tx = cmd_tx.clone();
        let weak = window.as_weak();
        window.on_add_url(move |url, mode| {
            let url = url.trim().to_owned();
            if url.is_empty() {
                return;
            }
            let queue_id = VIEW.with_borrow(|v| v.filter);
            let _ = tx.send(Request::Add(AddDownload {
                url,
                queue_id,
                video: video::quality_of_mode(mode),
                ..Default::default()
            }));
            if let Some(w) = weak.upgrade() {
                w.set_new_url("".into());
                w.set_add_mode(0);
            }
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_set_clipboard_monitor(move |on| {
            let _ = tx.send(Request::SetSettings(SettingsPatch {
                clipboard_monitor: Some(on),
                ..Default::default()
            }));
        });
    }
    {
        let tx = cmd_tx.clone();
        let weak = window.as_weak();
        window.on_accept_offer(move |mode| {
            let Some(w) = weak.upgrade() else { return };
            let url = w.get_offer_url().to_string();
            clear_offer(&w);
            if url.is_empty() {
                return;
            }
            let queue_id = VIEW.with_borrow(|v| v.filter);
            let _ = tx.send(Request::Add(AddDownload {
                url,
                queue_id,
                video: video::quality_of_mode(mode),
                ..Default::default()
            }));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_set_video_quality(move |index| {
            let _ = tx.send(Request::SetSettings(SettingsPatch {
                video_quality: video::quality_of_mode(index + 1),
                ..Default::default()
            }));
        });
    }
    {
        let tx = cmd_tx.clone();
        let weak = window.as_weak();
        window.on_language_selected(move |index| {
            if let Some(w) = weak.upgrade() {
                let _ = tx.send(language::select(&w, index));
            }
        });
    }
    {
        let tx = cmd_tx.clone();
        let weak = window.as_weak();
        window.on_settings_opened(move || {
            if let Some(r) = weak.upgrade().and_then(|w| language::settings_opened(&w)) {
                let _ = tx.send(r);
            }
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_check_antivirus(move || {
            let _ = tx.send(Request::GetAntivirus);
        });
    }
    {
        let weak = window.as_weak();
        window.on_new_language(move || {
            let opened = rusc_i18n::create_template()
                .and_then(|path| open_with_system(&path.to_string_lossy()));
            if let Err(e) = opened {
                show_error(&weak, t!("Erro ao criar o arquivo de idioma: {e}", e));
            }
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_set_defender_scan(move |on| {
            let _ = tx.send(Request::SetSettings(SettingsPatch {
                defender_scan: Some(on),
                ..Default::default()
            }));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_scan(move |id| {
            let _ = tx.send(Request::Scan { id: id.into() });
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_install_tools(move || {
            let _ = tx.send(Request::InstallTools);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_update_tools(move || {
            let _ = tx.send(Request::UpdateTools);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_set_update_check(move |on| {
            let _ = tx.send(Request::SetSettings(SettingsPatch {
                update_check: Some(on),
                ..Default::default()
            }));
        });
    }
    window.set_from_store(rusc_ipc::app::is_packaged());
    {
        let tx = cmd_tx.clone();
        window.on_set_browser_capture(move |on| {
            let _ = tx.send(Request::SetSettings(SettingsPatch {
                browser_capture: Some(on),
                ..Default::default()
            }));
        });
    }
    {
        let tx = cmd_tx.clone();
        let weak = window.as_weak();
        window.on_check_app_update(move || {
            let _ = tx.send(Request::CheckAppUpdate);
            if let Some(w) = weak.upgrade() {
                update::forget_dismissal(&w);
            }
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_install_app_update(move || {
            let _ = tx.send(Request::InstallAppUpdate);
        });
    }
    {
        let weak = window.as_weak();
        window.on_open_update_page(move || {
            if let Err(e) = open_with_system(update::PAGE) {
                show_error(&weak, t!("Erro ao abrir o navegador: {e}", e));
            }
        });
    }
    {
        let weak = window.as_weak();
        window.on_dismiss_app_update(move || {
            if let Some(w) = weak.upgrade() {
                update::dismiss(&w);
            }
        });
    }
    {
        let weak = window.as_weak();
        window.on_dismiss_tools(move || {
            if let Some(w) = weak.upgrade() {
                VIEW.with_borrow_mut(|v| v.dismiss_tools(&w));
            }
        });
    }
    {
        let weak = window.as_weak();
        window.on_dismiss_offer(move || {
            if let Some(w) = weak.upgrade() {
                clear_offer(&w);
            }
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_pause(move |id| {
            let _ = tx.send(Request::Pause { id: id.into() });
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_resume(move |id| {
            let _ = tx.send(Request::Resume { id: id.into() });
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_remove(move |id| {
            let _ = tx.send(Request::Remove {
                id: id.into(),
                delete_file: false,
            });
        });
    }
    {
        let tx = cmd_tx.clone();
        let weak = window.as_weak();
        window.on_refresh_url(move |id, url| {
            let url = url.trim().to_owned();
            let Some(w) = weak.upgrade() else { return };
            if url.is_empty() {
                set_brief_status(
                    &w,
                    t!("Cole o novo link no campo de cima e clique em \"Atualizar link\""),
                );
                return;
            }
            w.set_new_url("".into());
            w.set_status_text(t!("Verificando o novo link...").into());
            let _ = tx.send(Request::RefreshUrl { id: id.into(), url });
        });
    }
    {
        let tx = cmd_tx.clone();
        let weak = window.as_weak();
        window.on_limits_edited(move || {
            let (tx, weak) = (tx.clone(), weak.clone());
            LIMITS_TIMER.with(|t| {
                t.start(slint::TimerMode::SingleShot, LIMITS_DELAY, move || {
                    if let Some(w) = weak.upgrade() {
                        let _ = tx.send(limits_request(&w));
                    }
                });
            });
        });
    }
    {
        let weak = window.as_weak();
        window.on_open_file(move |path| {
            if let Err(e) = open_file(path.as_str()) {
                show_error(&weak, t!("Erro ao abrir o arquivo: {e}", e));
            }
        });
    }
    {
        let weak = window.as_weak();
        window.on_open_folder(move |path| {
            if let Err(e) = open_folder(path.as_str()) {
                show_error(&weak, t!("Erro ao abrir a pasta: {e}", e));
            }
        });
    }
    {
        let weak = window.as_weak();
        window.on_queue_selected(move |index| {
            let Some(w) = weak.upgrade() else { return };
            VIEW.with_borrow_mut(|v| v.select(&w, usize::try_from(index).unwrap_or(0)));
        });
    }
    window.on_search_changed(|text, month| {
        let month = usize::try_from(month).unwrap_or(0);
        VIEW.with_borrow_mut(|v| v.set_search(&text, month));
    });
    find_shortcut(&window);
    {
        let weak = window.as_weak();
        window.on_new_queue(move || {
            let Some(w) = weak.upgrade() else { return };
            w.set_form(queues::new_form());
            w.set_editing_queue(true);
        });
    }
    {
        let weak = window.as_weak();
        window.on_edit_queue(move || {
            let Some(w) = weak.upgrade() else { return };
            if let Some(q) = VIEW.with_borrow(|v| v.selected_queue().cloned()) {
                w.set_form(queues::form_of(&q));
                w.set_editing_queue(true);
            }
        });
    }
    {
        let tx = cmd_tx.clone();
        let weak = window.as_weak();
        window.on_save_queue(move |form| {
            let Some(w) = weak.upgrade() else { return };
            let config = match VIEW.with_borrow(|v| queues::config_of(&form, &v.queues)) {
                Ok(c) => c,
                Err(e) => {
                    set_brief_status(&w, t!("Erro: {e}", e));
                    return;
                }
            };
            let id = QueueId::from(form.id);
            let request = if id == 0 {
                VIEW.with_borrow_mut(|v| v.select_new_queue = true);
                Request::AddQueue(config)
            } else {
                Request::UpdateQueue { id, config }
            };
            let _ = tx.send(request);
            w.set_editing_queue(false);
        });
    }
    {
        let tx = cmd_tx.clone();
        let weak = window.as_weak();
        window.on_delete_queue(move |id| {
            let _ = tx.send(Request::RemoveQueue { id: id.into() });
            if let Some(w) = weak.upgrade() {
                w.set_editing_queue(false);
            }
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_start_queue_now(move || {
            if let Some(id) = VIEW.with_borrow(|v| v.filter) {
                let _ = tx.send(Request::StartQueueNow { id });
            }
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_cancel_finish(move || {
            let _ = tx.send(Request::CancelFinish);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_move_to_queue(move |id, queue_id| {
            let _ = tx.send(Request::MoveToQueue {
                id: id.into(),
                queue_id: queue_id.into(),
            });
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_reorder(move |id, to| {
            let to = match to {
                0 => MoveTo::Top,
                1 => MoveTo::Up,
                2 => MoveTo::Down,
                _ => MoveTo::Bottom,
            };
            let _ = tx.send(Request::Reorder { id: id.into(), to });
        });
    }
    {
        let weak = window.as_weak();
        window.on_edit_rule(move |index| {
            if let Some(w) = weak.upgrade() {
                VIEW.with_borrow(|v| rules::edit(&w, index, &v.queues));
            }
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_save_rule(move |form| {
            let _ = tx.send(VIEW.with_borrow(|v| rules::save(&form, &v.queues)));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_toggle_rule(move |index, on| {
            let _ = tx.send(rules::toggle(index, on));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_remove_rule(move |index| {
            let _ = tx.send(rules::remove(index));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_shift_rule(move |index, up| {
            let _ = tx.send(rules::shift(index, up));
        });
    }
    {
        let weak = window.as_weak();
        let tx = cmd_tx.clone();
        window.on_pick_plugin(move || {
            let Some(w) = weak.upgrade() else { return };
            let tx = tx.clone();
            plugins::pick(&w, move |path| {
                let _ = slint::invoke_from_event_loop(move || {
                    let _ = tx.send(plugins::inspect(path));
                });
            });
        });
    }
    {
        let weak = window.as_weak();
        let tx = cmd_tx.clone();
        window.on_toggle_plugin(move |id, on| {
            let Some(w) = weak.upgrade() else { return };
            if let Some(r) = plugins::toggle(&w, &id, on) {
                let _ = tx.send(r);
            }
        });
    }
    {
        let weak = window.as_weak();
        window.on_configure_plugin(move |id| {
            if let Some(w) = weak.upgrade() {
                plugins::configure(&w, &id);
            }
        });
    }
    {
        let weak = window.as_weak();
        window.on_remove_plugin(move |id| {
            if let Some(w) = weak.upgrade() {
                plugins::ask_remove(&w, &id);
            }
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_confirm_plugin(move || {
            if let Some(r) = plugins::confirm() {
                let _ = tx.send(r);
            }
        });
    }
    {
        let weak = window.as_weak();
        let tx = cmd_tx.clone();
        window.on_save_plugin(move || {
            if let Some(r) = weak.upgrade().and_then(|w| plugins::save(&w)) {
                let _ = tx.send(r);
            }
        });
    }
    {
        let weak = window.as_weak();
        window.on_close_plugin_panel(move || {
            if let Some(w) = weak.upgrade() {
                plugins::close(&w);
            }
        });
    }
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime tokio");
        rt.block_on(ipc_loop(weak, cmd_rx));
    });

    window.run()?;
    // Fechou logo depois de mexer num limite: envia antes de sair.
    if LIMITS_TIMER.with(slint::Timer::running) {
        let _ = cmd_tx.send(limits_request(&window));
        std::thread::sleep(Duration::from_millis(200));
    }
    // Fechou o aviso: há alguém no PC, então nada de desligar.
    if window.get_finish_counting() {
        let _ = cmd_tx.send(Request::CancelFinish);
        std::thread::sleep(Duration::from_millis(200));
    }
    Ok(())
}

/// Aplica uma atualização na thread da interface.
fn apply(weak: &Weak<MainWindow>, update: UiUpdate) {
    let weak = weak.clone();
    let _ = slint::invoke_from_event_loop(move || {
        let Some(w) = weak.upgrade() else { return };
        match update {
            UiUpdate::Replace(list) => {
                VIEW.with_borrow_mut(|v| v.replace(&w, list));
                missing::check_now(&w);
            }
            UiUpdate::Upsert(info) => VIEW.with_borrow_mut(|v| v.upsert(&w, info)),
            UiUpdate::Remove(id) => VIEW.with_borrow_mut(|v| v.remove(&w, id)),
            UiUpdate::Antivirus(other) => w.set_other_antivirus(other.unwrap_or_default().into()),
            UiUpdate::Tools(t) => VIEW.with_borrow_mut(|v| v.set_tools(&w, t)),
            UiUpdate::AppUpdate(u) => update::set(&w, u),
            UiUpdate::Finish(f) => finish::set(&w, &f),
            UiUpdate::Rules(list) => VIEW.with_borrow(|v| rules::set(&w, list, &v.queues)),
            UiUpdate::Plugins(list, reply) => plugins::set(&w, list, reply),
            UiUpdate::PluginPreview(p) => plugins::preview(&w, &p),
            UiUpdate::Queues(list) => VIEW.with_borrow_mut(|v| {
                v.set_queues(&w, list);
                rules::refresh(&w, &v.queues);
            }),
            UiUpdate::QueueUpsert(q) => VIEW.with_borrow_mut(|v| {
                v.upsert_queue(&w, q);
                rules::refresh(&w, &v.queues);
            }),
            UiUpdate::QueueRemoved(id) => VIEW.with_borrow_mut(|v| {
                v.remove_queue(&w, id);
                rules::refresh(&w, &v.queues);
            }),
            UiUpdate::Settings(s) => {
                // Não desfaz o que o usuário ainda está digitando.
                if !LIMITS_TIMER.with(slint::Timer::running) {
                    w.set_speed_limit_kib(i32::try_from(s.speed_limit / 1024).unwrap_or(i32::MAX));
                    w.set_max_total(i32::try_from(s.max_total).unwrap_or(0));
                }
                language::set(&w, &s.language);
                w.set_clipboard_monitor(s.clipboard_monitor);
                w.set_defender_scan(s.defender_scan);
                w.set_update_check(s.update_check);
                w.set_browser_capture(s.browser_capture);
                w.set_video_quality(video::index_of(s.video_quality));
                if !s.clipboard_monitor {
                    clear_offer(&w);
                }
            }
            UiUpdate::Status(text) => w.set_status_text(text.into()),
            UiUpdate::Error(text) => set_brief_status(&w, text),
            UiUpdate::Show => bring_to_front(&w),
            UiUpdate::Offer(url, name, is_video) => {
                w.set_offer_video(is_video);
                w.set_offer_quality(0);
                w.set_offer_url(url.into());
                w.set_offer_name(name.into());
                show_without_focus(&w);
            }
        }
    });
}

/// Tira a faixa do link copiado.
fn clear_offer(w: &MainWindow) {
    w.set_offer_url("".into());
    w.set_offer_name("".into());
}

/// Mostra, desminimiza e dá foco à janela. O núcleo libera o foco para nós
/// (`AllowSetForegroundWindow`) antes de pedir, então o Windows permite.
fn bring_to_front(w: &MainWindow) {
    use slint::winit_030::WinitWindowAccessor;
    let _ = w.show();
    w.window().with_winit_window(|win| {
        win.set_minimized(false);
        win.focus_window();
    });
}

/// Ctrl+F abre a busca, esteja o foco onde estiver (ou em lugar nenhum).
fn find_shortcut(w: &MainWindow) {
    use slint::winit_030::{EventResult, WinitWindowAccessor, winit};
    use winit::{event::WindowEvent, keyboard::Key};
    let weak = w.as_weak();
    let mut ctrl = false;
    w.window().on_winit_window_event(move |_, event| {
        match event {
            WindowEvent::ModifiersChanged(m) => {
                // Com Alt junto é AltGr, que digita caracteres.
                ctrl = m.state().control_key() && !m.state().alt_key();
            }
            WindowEvent::KeyboardInput { event, .. } if ctrl && event.state.is_pressed() => {
                let is_f =
                    matches!(&event.logical_key, Key::Character(c) if c.eq_ignore_ascii_case("f"));
                if let (true, Some(w)) = (is_f, weak.upgrade()) {
                    w.invoke_open_search();
                    return EventResult::PreventDefault;
                }
            }
            _ => {}
        }
        EventResult::Propagate
    });
}

/// Mostra e desminimiza a janela sem tomar o foco de quem está usando outro
/// programa: o Windows só pisca o botão na barra de tarefas.
fn show_without_focus(w: &MainWindow) {
    use slint::winit_030::{WinitWindowAccessor, winit::window::UserAttentionType};
    let _ = w.show();
    w.window().with_winit_window(|win| {
        win.set_minimized(false);
        win.request_user_attention(Some(UserAttentionType::Informational));
    });
}

/// Linha da lista. `queue_name` é acrescentado aos detalhes (na visão "Todas as filas").
/// `place`: a vez dele na fila (só para quem está esperando).
/// `tools_ready`: os componentes de vídeo existem.
/// `missing`: o arquivo concluído não está mais na pasta.
fn to_item(
    d: &DownloadInfo,
    queue_name: Option<&str>,
    place: Option<usize>,
    tools_ready: bool,
    missing: bool,
) -> DownloadItem {
    let mut detail = if video::is_waiting(d) && !tools_ready {
        t!("Na fila · aguardando os componentes de vídeo")
    } else {
        format::detail(d, place, missing)
    };
    if let Some(q) = queue_name {
        detail = format!("{q} · {detail}");
    }
    let completed = d.status == DownloadStatus::Completed;
    // Não oferecemos "Abrir" para o que o Defender condenou.
    let condemned = matches!(d.scan, Some(ScanState::Threat { .. } | ScanState::Removed));
    DownloadItem {
        id: i32::try_from(d.id).unwrap_or(i32::MAX),
        name: if d.file_name.is_empty() {
            d.url.clone().into()
        } else {
            d.file_name.clone().into()
        },
        detail: detail.into(),
        date: format::date(d.created_at, &chrono::Local::now(), format::date_order()).into(),
        queued: d.status == DownloadStatus::Queued,
        queue_id: i32::try_from(d.queue_id).unwrap_or(1),
        progress: match d.total_size {
            Some(t) if t > 0 => (d.downloaded as f64 / t as f64) as f32,
            _ => 0.0,
        },
        can_pause: matches!(
            d.status,
            DownloadStatus::Queued | DownloadStatus::Downloading
        ),
        can_resume: d.status.is_resumable_by_user(),
        alert: d.status == DownloadStatus::Failed || condemned,
        completed,
        missing,
        can_open: completed && !condemned && !missing,
        can_scan: completed && !missing && d.scan != Some(ScanState::Scanning),
        path: file_path(d).to_string_lossy().into_owned().into(),
    }
}

/// Onde fica o arquivo pronto.
fn file_path(d: &DownloadInfo) -> std::path::PathBuf {
    std::path::Path::new(&d.dir).join(&d.file_name)
}

/// Quanto tempo um erro ou uma dica fica no rodapé.
const STATUS_TTL: Duration = Duration::from_secs(8);

/// Texto que some do rodapé depois de [`STATUS_TTL`] (se ninguém tiver
/// escrito outra coisa por cima).
fn set_brief_status(w: &MainWindow, text: String) {
    w.set_status_text(text.clone().into());
    let weak = w.as_weak();
    slint::Timer::single_shot(STATUS_TTL, move || {
        if let Some(w) = weak.upgrade() {
            if w.get_status_text() == text.as_str() {
                w.set_status_text(STATUS_OK.into());
            }
        }
    });
}

/// Mostra um erro a partir da própria thread da interface.
fn show_error(weak: &Weak<MainWindow>, text: String) {
    if let Some(w) = weak.upgrade() {
        set_brief_status(&w, text);
    }
}

/// Sem avisos: o rodapé volta a mostrar o resumo da fila.
const STATUS_OK: &str = "";

/// Abre o arquivo com o programa padrão do Windows.
fn open_file(path: &str) -> std::io::Result<()> {
    if !std::path::Path::new(path).exists() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            t!("o arquivo não existe mais"),
        ));
    }
    open_with_system(path)
}

/// Arquivo no programa padrão, endereço no navegador padrão.
fn open_with_system(target: &str) -> std::io::Result<()> {
    let mut cmd = std::process::Command::new(if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    });
    cmd.arg(target).spawn().map(|_| ())
}

/// Abre o Explorer na pasta do arquivo, com ele selecionado.
fn open_folder(path: &str) -> std::io::Result<()> {
    let file = std::path::Path::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = std::process::Command::new("explorer");
        if file.exists() {
            // `/select,"C:\pasta\arquivo"` precisa chegar sem as aspas
            // reescapadas pelo Rust, por isso `raw_arg`.
            cmd.raw_arg(format!("/select,\"{path}\""));
        } else if let Some(dir) = file.parent() {
            cmd.arg(dir);
        }
        cmd.spawn().map(|_| ())
    }
    #[cfg(not(windows))]
    {
        let dir = file.parent().unwrap_or(file);
        std::process::Command::new("xdg-open")
            .arg(dir)
            .spawn()
            .map(|_| ())
    }
}

/// Conecta ao núcleo (iniciando-o se preciso), mantém a lista sincronizada
/// e envia os comandos da janela. Reconecta sozinho se a conexão cair.
async fn ipc_loop(weak: Weak<MainWindow>, mut commands: mpsc::UnboundedReceiver<Request>) {
    let mut tried_spawn = false;
    let mut next_id: u64 = 1;
    loop {
        let stream = match transport::connect().await {
            Ok(s) => s,
            Err(_) => {
                if !tried_spawn {
                    tried_spawn = true;
                    let msg = match spawn_core() {
                        Ok(()) => t!("Iniciando o núcleo..."),
                        Err(e) => t!("Não foi possível iniciar o núcleo: {e}", e),
                    };
                    apply(&weak, UiUpdate::Status(msg));
                } else {
                    apply(
                        &weak,
                        UiUpdate::Status(t!("Sem conexão com o núcleo; tentando de novo...")),
                    );
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
                continue;
            }
        };
        apply(&weak, UiUpdate::Status(STATUS_OK.into()));

        let (mut reader, mut writer) = tokio::io::split(stream);
        // Leitura numa tarefa própria: `read_message` não pode ser
        // interrompida no meio de uma mensagem.
        let (msg_tx, mut msg_rx) = mpsc::unbounded_channel::<ServerMessage>();
        let reader_task = tokio::spawn(async move {
            while let Ok(Some(m)) = read_message::<_, ServerMessage>(&mut reader).await {
                if msg_tx.send(m).is_err() {
                    break;
                }
            }
        });

        let hello = [
            Request::Hello {
                client: "rusc-ui".into(),
                protocol: PROTOCOL_VERSION,
            },
            Request::ListQueues,
            Request::ListRules,
            Request::ListPlugins,
            Request::List,
            Request::GetSettings,
            Request::GetTools,
            Request::GetAntivirus,
            Request::GetAppUpdate,
            Request::GetFinish,
        ];
        let mut ok = true;
        for request in hello {
            let env = RequestEnvelope {
                id: next_id,
                request,
            };
            next_id += 1;
            if write_message(&mut writer, &env).await.is_err() {
                ok = false;
                break;
            }
        }

        if ok {
            loop {
                tokio::select! {
                    cmd = commands.recv() => {
                        let Some(request) = cmd else {
                            // Janela fechada.
                            reader_task.abort();
                            return;
                        };
                        let env = RequestEnvelope { id: next_id, request };
                        next_id += 1;
                        if write_message(&mut writer, &env).await.is_err() {
                            break;
                        }
                    }
                    msg = msg_rx.recv() => match msg {
                        // Usuário escolheu "Sair" na bandeja ou o instalador pediu:
                        // fecha a janela também e para por aqui, senão ela
                        // iniciaria o núcleo de novo ao perder a conexão.
                        Some(ServerMessage::Event { event: Event::ShuttingDown }) => {
                            let _ = slint::quit_event_loop();
                            reader_task.abort();
                            return;
                        }
                        Some(m) => handle_message(&weak, m),
                        None => break,
                    },
                }
            }
        }
        reader_task.abort();
        apply(
            &weak,
            UiUpdate::Status(t!("Conexão com o núcleo perdida; reconectando...")),
        );
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

fn handle_message(weak: &Weak<MainWindow>, msg: ServerMessage) {
    match msg {
        ServerMessage::Response { error: Some(e), .. } => {
            apply(weak, UiUpdate::Error(t!("Erro: {e}", e)))
        }
        ServerMessage::Response { data: Some(d), .. } => {
            // Uma ação deu certo: tira do rodapé o erro (ou o "Verificando...") anterior.
            // A pergunta do antivírus se repete sozinha, não é uma ação.
            if !matches!(d, ResponseData::Antivirus { .. }) {
                apply(weak, UiUpdate::Status(STATUS_OK.into()));
            }
            match d {
                ResponseData::Downloads(list) => apply(weak, UiUpdate::Replace(list)),
                ResponseData::Download(info) => apply(weak, UiUpdate::Upsert(info)),
                ResponseData::Settings(s) => apply(weak, UiUpdate::Settings(s)),
                ResponseData::Queues(list) => apply(weak, UiUpdate::Queues(list)),
                ResponseData::Queue(q) => apply(weak, UiUpdate::QueueUpsert(q)),
                ResponseData::Rules(list) => apply(weak, UiUpdate::Rules(list)),
                ResponseData::Plugins(list) => apply(weak, UiUpdate::Plugins(list, true)),
                ResponseData::PluginPreview(p) => apply(weak, UiUpdate::PluginPreview(p)),
                ResponseData::Tools(t) => apply(weak, UiUpdate::Tools(t)),
                ResponseData::AppUpdate(u) => apply(weak, UiUpdate::AppUpdate(u)),
                ResponseData::Finish(f) => apply(weak, UiUpdate::Finish(f)),
                ResponseData::Antivirus { replacing_defender } => {
                    apply(weak, UiUpdate::Antivirus(replacing_defender));
                }
                ResponseData::Hello { .. } | ResponseData::Ok => {}
            }
        }
        ServerMessage::Response { .. } => {}
        ServerMessage::Event { event } => match event {
            Event::DownloadAdded { download } | Event::DownloadUpdated { download } => {
                apply(weak, UiUpdate::Upsert(download));
            }
            Event::DownloadRemoved { id } => apply(weak, UiUpdate::Remove(id)),
            Event::SettingsChanged { settings } => apply(weak, UiUpdate::Settings(settings)),
            Event::QueueChanged { queue } => apply(weak, UiUpdate::QueueUpsert(queue)),
            Event::QueueRemoved { id } => apply(weak, UiUpdate::QueueRemoved(id)),
            Event::RulesChanged { rules } => apply(weak, UiUpdate::Rules(rules)),
            Event::PluginsChanged { plugins } => apply(weak, UiUpdate::Plugins(plugins, false)),
            Event::ShowWindow => apply(weak, UiUpdate::Show),
            Event::ClipboardOffer {
                url,
                file_name,
                video,
            } => {
                apply(weak, UiUpdate::Offer(url, file_name, video));
            }
            Event::ToolsChanged { tools } => apply(weak, UiUpdate::Tools(tools)),
            Event::AppUpdateChanged { update } => apply(weak, UiUpdate::AppUpdate(update)),
            Event::FinishChanged { finish } => apply(weak, UiUpdate::Finish(finish)),
            // Tratado em `ipc_loop`.
            Event::ShuttingDown => {}
        },
    }
}

/// Inicia o núcleo em segundo plano, sem janela de console.
fn spawn_core() -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    let core = exe.with_file_name(if cfg!(windows) {
        "rusc-core.exe"
    } else {
        "rusc-core"
    });
    let mut cmd = std::process::Command::new(core);
    cmd.arg(rusc_ipc::app::TRAY_ONLY);
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn().map(|_| ())
}
