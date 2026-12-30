//! Atende clientes (interface e, via `rusc-host`, a extensão) pelo protocolo `rusc-ipc`.

use rusc_ipc::transport::Listener;
use rusc_ipc::{
    Event, PROTOCOL_VERSION, Request, RequestEnvelope, ResponseData, ServerMessage, read_message,
    write_message,
};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{broadcast, mpsc};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

use crate::Engine;

/// Nome com que a janela se apresenta no `Hello`.
pub const UI_CLIENT: &str = "rusc-ui";

/// Quantas janelas (`rusc-ui`) estão conectadas agora. Há um só núcleo por
/// processo, então um contador global basta.
static UI_CLIENTS: AtomicUsize = AtomicUsize::new(0);

/// Há alguma janela aberta e conectada?
pub fn ui_connected() -> bool {
    UI_CLIENTS.load(Ordering::SeqCst) > 0
}

/// Conta a janela enquanto a conexão dela estiver viva.
struct UiGuard;

impl UiGuard {
    fn new() -> Self {
        UI_CLIENTS.fetch_add(1, Ordering::SeqCst);
        Self
    }
}

impl Drop for UiGuard {
    fn drop(&mut self) {
        UI_CLIENTS.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Quanto esperar, ao encerrar, até o aviso chegar às janelas abertas.
const GOODBYE: Duration = Duration::from_secs(2);

/// Aceita conexões até `shutdown` disparar.
pub async fn serve(engine: Engine, mut listener: Listener, shutdown: CancellationToken) {
    let mut clients = JoinSet::new();
    loop {
        tokio::select! {
            _ = shutdown.cancelled() => break,
            Some(_) = clients.join_next() => {}
            conn = listener.accept() => match conn {
                Ok(stream) => {
                    debug!("cliente conectado");
                    clients.spawn(handle_client(engine.clone(), stream, shutdown.clone()));
                }
                Err(e) => {
                    warn!("falha ao aceitar conexão: {e}");
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
            }
        }
    }
    // Sem o aviso de encerramento, a janela acharia que o núcleo caiu e o
    // iniciaria de novo.
    let _ = tokio::time::timeout(GOODBYE, clients.join_all()).await;
}

/// Conversa com um cliente: lê pedidos, responde e repassa eventos.
pub async fn handle_client<S>(engine: Engine, stream: S, shutdown: CancellationToken)
where
    S: AsyncRead + AsyncWrite + Send + 'static,
{
    let (mut reader, mut writer) = tokio::io::split(stream);
    let (tx, mut rx) = mpsc::channel::<ServerMessage>(256);

    let writer_task = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if let Err(e) = write_message(&mut writer, &msg).await {
                debug!("cliente desconectou: {e}");
                break;
            }
        }
    });

    let mut events = engine.subscribe();
    let ev_tx = tx.clone();
    let forward_task = tokio::spawn(async move {
        loop {
            match events.recv().await {
                Ok(event) => {
                    if ev_tx.send(ServerMessage::Event { event }).await.is_err() {
                        break;
                    }
                }
                // Cliente lento: perde atualizações intermediárias, sem problema.
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    let mut ui_guard = None;
    loop {
        let msg = tokio::select! {
            _ = shutdown.cancelled() => {
                // Avisa a janela para ela fechar em vez de reabrir o núcleo.
                let _ = tx.try_send(ServerMessage::Event { event: Event::ShuttingDown });
                break;
            }
            m = read_message::<_, RequestEnvelope>(&mut reader) => m,
        };
        let env = match msg {
            Ok(Some(env)) => env,
            Ok(None) => break,
            Err(e) => {
                warn!("mensagem inválida do cliente: {e}");
                break;
            }
        };
        let ui_hello = ui_guard.is_none()
            && matches!(&env.request, Request::Hello { client, .. } if client == UI_CLIENT);
        if ui_hello {
            ui_guard = Some(UiGuard::new());
        }
        let reply = dispatch(&engine, env.id, env.request, &shutdown).await;
        if tx.send(reply).await.is_err() {
            break;
        }
        // Janela aberta por causa de um link copiado: entrega a oferta.
        if let Some(event) = ui_hello.then(|| engine.take_pending_offer()).flatten() {
            let _ = tx.send(ServerMessage::Event { event }).await;
        }
    }

    drop(ui_guard);
    forward_task.abort();
    drop(tx);
    let _ = writer_task.await;
    debug!("conexão encerrada");
}

pub(crate) async fn dispatch(
    engine: &Engine,
    id: u64,
    req: Request,
    shutdown: &CancellationToken,
) -> ServerMessage {
    let result: anyhow::Result<ResponseData> = async {
        Ok(match req {
            Request::Hello { client, protocol } => {
                info!("cliente \"{client}\" conectado (protocolo {protocol})");
                ResponseData::Hello {
                    server_version: env!("CARGO_PKG_VERSION").to_owned(),
                    protocol: PROTOCOL_VERSION,
                }
            }
            Request::Add(add) => ResponseData::Download(engine.add(add)?),
            Request::List => ResponseData::Downloads(engine.list()?),
            Request::Pause { id } => ResponseData::Download(engine.pause(id).await?),
            Request::Resume { id } => ResponseData::Download(engine.resume(id)?),
            Request::Remove { id, delete_file } => {
                engine.remove(id, delete_file).await?;
                ResponseData::Ok
            }
            Request::RefreshUrl { id, url } => {
                ResponseData::Download(engine.refresh_url(id, &url).await?)
            }
            Request::GetSettings => ResponseData::Settings(engine.settings()),
            Request::SetSettings(patch) => ResponseData::Settings(engine.set_settings(patch)?),
            Request::ListQueues => ResponseData::Queues(engine.queues()?),
            Request::AddQueue(config) => ResponseData::Queue(engine.add_queue(config).await?),
            Request::UpdateQueue { id, config } => {
                ResponseData::Queue(engine.update_queue(id, config).await?)
            }
            Request::RemoveQueue { id } => {
                engine.remove_queue(id).await?;
                ResponseData::Ok
            }
            Request::StartQueueNow { id } => ResponseData::Queue(engine.start_queue_now(id)?),
            Request::ListRules => ResponseData::Rules(engine.rules()),
            Request::SetRules { rules } => ResponseData::Rules(engine.set_rules(rules)?),
            Request::ListPlugins => ResponseData::Plugins(engine.plugins()?.list()),
            Request::InspectPlugin { path } => {
                ResponseData::PluginPreview(engine.plugins()?.inspect(path.as_ref())?)
            }
            Request::InstallPlugin { path, hash } => {
                ResponseData::Plugins(engine.plugins()?.install(path.as_ref(), &hash)?)
            }
            Request::EnablePlugin { id, enabled, hash } => {
                ResponseData::Plugins(engine.plugins()?.set_enabled(&id, enabled, &hash)?)
            }
            Request::SetPluginSettings { id, values } => {
                ResponseData::Plugins(engine.plugins()?.set_values(&id, values)?)
            }
            Request::RemovePlugin { id } => ResponseData::Plugins(engine.plugins()?.remove(&id)?),
            Request::GetFinish => ResponseData::Finish(engine.finish_info()),
            Request::CancelFinish => ResponseData::Finish(engine.cancel_finish()),
            Request::MoveToQueue { id, queue_id } => {
                ResponseData::Download(engine.move_to_queue(id, queue_id).await?)
            }
            Request::Reorder { id, to } => ResponseData::Download(engine.reorder(id, to)?),
            Request::Scan { id } => ResponseData::Download(engine.scan(id)?),
            Request::GetAntivirus => ResponseData::Antivirus {
                replacing_defender: engine.replacing_defender().await,
            },
            Request::GetTools => ResponseData::Tools(engine.tools_info().await),
            Request::InstallTools => ResponseData::Tools(engine.install_tools()?),
            Request::UpdateTools => ResponseData::Tools(engine.update_tools()?),
            Request::GetAppUpdate => ResponseData::AppUpdate(engine.app_update()),
            Request::CheckAppUpdate => {
                // Pode levar segundos: o resultado vai num evento.
                let checking = engine.clone();
                tokio::spawn(async move { checking.check_app_update().await });
                ResponseData::AppUpdate(engine.app_update())
            }
            Request::InstallAppUpdate => ResponseData::AppUpdate(engine.install_app_update()?),
            Request::ShowWindow => {
                crate::window::open(engine);
                ResponseData::Ok
            }
            Request::PairBrowser { key, browser } => {
                engine.ask_pairing(crate::local::Pairing::new(&key, &browser)?)?;
                ResponseData::Ok
            }
            Request::Shutdown => {
                info!("encerramento pedido por um cliente");
                shutdown.cancel();
                ResponseData::Ok
            }
        })
    }
    .await;
    match result {
        Ok(data) => ServerMessage::ok(id, data),
        Err(e) => ServerMessage::err(id, format!("{e:#}")),
    }
}
