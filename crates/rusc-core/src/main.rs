//! Processo do núcleo: roda em segundo plano (ícone na bandeja), guarda o
//! estado e executa os downloads. A janela (`rusc-ui`) é só um cliente e pode
//! ser fechada à vontade.
//!
//! Só existe um núcleo por usuário: abrir `rusc-core.exe` de novo apenas
//! mostra a janela do que já está rodando.
//!
//! Opções de linha de comando:
//! * `--open`: abre a janela junto (é o que o atalho do menu Iniciar usa);
//! * `--quit`: encerra o núcleo em execução e espera ele terminar, para o
//!   instalador poder trocar os arquivos. Sai com 0 se encerrou, 3 se não
//!   havia núcleo rodando e 1 se não conseguiu.
//!
//! No build de release não há janela de console; o log vai para
//! `rusc-core.log` na pasta de dados. Variáveis úteis no desenvolvimento:
//! * `RUST_LOG=debug` — mais detalhes no log;
//! * `RUSC_DATA_DIR=C:\pasta` — onde ficam o banco `rusc.db` e o log.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod autostart;
#[cfg(windows)]
mod clipwatch;
#[cfg(windows)]
mod package;
mod quit;
#[cfg(windows)]
mod tray;

use anyhow::{Context, Result};
#[cfg(windows)]
use rusc_core::local;
use rusc_core::local::Pairing;
use rusc_core::plugins::{self, Network};
use rusc_core::tools::Tools;
use rusc_core::update::Updater;
use rusc_core::{Engine, Store, http, server};
use rusc_ipc::app;
use rusc_ipc::transport::{self, Listener};
use rusc_ipc::{Request, RequestEnvelope, ServerMessage, read_message, write_message};
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use tokio::runtime::Runtime;
use tokio_util::sync::CancellationToken;
use tracing::{error, info};
use tracing_subscriber::EnvFilter;

fn data_dir() -> Result<PathBuf> {
    let dir = match std::env::var_os("RUSC_DATA_DIR") {
        Some(d) => PathBuf::from(d),
        None => app::data_dir().context("pasta de dados do usuário não encontrada")?,
    };
    std::fs::create_dir_all(&dir)
        .with_context(|| format!("não foi possível criar {}", dir.display()))?;
    Ok(dir)
}

/// Log no terminal quando houver um; senão (release, sem console) num
/// arquivo que recomeça a cada execução para não crescer sem limite.
fn init_log(dir: &Path) {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    let builder = tracing_subscriber::fmt().with_env_filter(filter);
    if std::io::stderr().is_terminal() {
        builder.init();
    } else if let Ok(file) = std::fs::File::create(dir.join("rusc-core.log")) {
        builder
            .with_ansi(false)
            .with_writer(std::sync::Mutex::new(file))
            .init();
    }
}

fn main() -> ExitCode {
    let arg = std::env::args().nth(1);
    if arg.as_deref() == Some("--quit") {
        return quit::run();
    }
    // Só a cópia da loja recebe links `rusc://`.
    #[cfg(windows)]
    let pairing = app::is_packaged().then(package::pairing).flatten();
    #[cfg(not(windows))]
    let pairing = None;
    let open_window = match arg.as_deref() {
        _ if pairing.is_some() => false,
        Some("--open") => true,
        // O menu Iniciar abre a cópia da loja sem argumentos.
        #[cfg(windows)]
        None => app::is_packaged() && !package::started_with_windows(),
        _ => false,
    };
    let dir = match data_dir() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{e:#}");
            return ExitCode::FAILURE;
        }
    };
    init_log(&dir);
    // O do Windows, até ler as configurações.
    rusc_i18n::set_language("");
    match run(&dir, open_window, pairing) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            error!("{e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(dir: &Path, open_window: bool, pairing: Option<Pairing>) -> Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("falha ao iniciar o runtime")?;
    let _guard = rt.enter();

    // Abre o canal antes de tudo: é ele que garante a instância única.
    let listener = match Listener::bind() {
        Ok(l) => l,
        Err(e) => {
            let request = match &pairing {
                Some(p) => Request::PairBrowser {
                    key: p.key().to_owned(),
                    browser: p.browser().to_lowercase(),
                },
                None => Request::ShowWindow,
            };
            if rt.block_on(ask_running_core(request)).is_ok() {
                info!("o núcleo já está em execução; pedido passado a ele");
                return Ok(());
            }
            return Err(e).context("não foi possível abrir o canal IPC");
        }
    };

    let store = Store::open(&dir.join("rusc.db"))?;
    let engine = Engine::new(store, http::build_client()?, Engine::default_settings())?;
    rusc_i18n::set_language(&engine.settings().language);
    engine.set_tools(Tools::new(dir.join("tools")));
    // A cópia da loja é atualizada pela própria loja.
    if !app::is_packaged() {
        engine.set_updater(Updater::new(dir.join("update")));
    }
    engine.set_plugins(dir.join("plugins"), plugins::runner()?, Network::Public)?;
    engine.set_power(rusc_core::power::run);
    engine.start()?;
    #[cfg(windows)]
    if let Err(e) = clipwatch::start(ClipboardActions(engine.clone())) {
        // O resto do núcleo funciona sem isso.
        tracing::warn!("área de transferência não monitorada: {e:#}");
    }
    info!("núcleo pronto (dados em {})", dir.display());

    let shutdown = CancellationToken::new();
    // Nas outras cópias a extensão chega pelo `rusc-host`: nenhuma porta abre.
    #[cfg(windows)]
    if app::is_packaged() {
        engine.set_ask_pairing(package::ask_pairing);
        rt.spawn(local::run(engine.clone(), shutdown.clone()));
    }
    {
        let shutdown = shutdown.clone();
        rt.spawn(async move {
            if tokio::signal::ctrl_c().await.is_ok() {
                info!("Ctrl+C recebido, encerrando...");
                shutdown.cancel();
            }
        });
    }
    let server = rt.spawn(server::serve(engine.clone(), listener, shutdown.clone()));
    if open_window {
        rusc_core::window::open(&engine);
    }
    if let Some(pairing) = pairing {
        engine.ask_pairing(pairing)?;
    }

    wait_for_shutdown(&rt, &engine, &shutdown);

    rt.block_on(async {
        let _ = server.await;
        engine.shutdown().await;
    });
    info!("núcleo encerrado; progresso salvo");
    Ok(())
}

/// Segunda instância: passa o pedido (mostrar a janela ou conectar um
/// navegador) ao núcleo que já roda.
async fn ask_running_core(request: Request) -> Result<()> {
    #[cfg(windows)]
    tray::allow_foreground();
    let stream = transport::connect().await?;
    let (mut reader, mut writer) = tokio::io::split(stream);
    let env = RequestEnvelope { id: 1, request };
    write_message(&mut writer, &env).await?;
    // Espera a resposta (eventos podem chegar antes dela).
    while let Some(msg) = read_message::<_, ServerMessage>(&mut reader).await? {
        if let ServerMessage::Response { error, .. } = msg {
            return match error {
                Some(e) => Err(anyhow::anyhow!(e)),
                None => Ok(()),
            };
        }
    }
    anyhow::bail!("o núcleo fechou a conexão")
}

/// Fica no ícone da bandeja até alguém pedir para sair.
#[cfg(windows)]
fn wait_for_shutdown(rt: &Runtime, engine: &Engine, shutdown: &CancellationToken) {
    let actions = TrayActions {
        rt: rt.handle().clone(),
        engine: engine.clone(),
        shutdown: shutdown.clone(),
    };
    let result = tray::run(&actions, |handle| {
        let shutdown = shutdown.clone();
        let mut events = engine.subscribe();
        rt.spawn(async move {
            loop {
                tokio::select! {
                    () = shutdown.cancelled() => return handle.quit(),
                    event = events.recv() => match event {
                        Ok(rusc_ipc::Event::SettingsChanged { .. }) => handle.refresh(),
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                            shutdown.cancelled().await;
                            return handle.quit();
                        }
                        _ => {}
                    },
                }
            }
        });
    });
    match result {
        Ok(()) => shutdown.cancel(),
        Err(e) => {
            // Sem bandeja o núcleo continua útil: a janela ainda o controla.
            tracing::warn!("{e:#}");
            rt.block_on(shutdown.cancelled());
        }
    }
}

#[cfg(not(windows))]
fn wait_for_shutdown(rt: &Runtime, _engine: &Engine, shutdown: &CancellationToken) {
    rt.block_on(shutdown.cancelled());
}

#[cfg(windows)]
struct TrayActions {
    rt: tokio::runtime::Handle,
    engine: Engine,
    shutdown: CancellationToken,
}

#[cfg(windows)]
impl tray::Actions for TrayActions {
    fn open_window(&self) {
        tray::allow_foreground();
        rusc_core::window::open(&self.engine);
    }

    fn pause_all(&self) {
        let engine = self.engine.clone();
        self.rt.spawn(async move {
            match engine.pause_all().await {
                Ok(n) => info!("{n} download(s) pausado(s) pela bandeja"),
                Err(e) => tracing::warn!("falha ao pausar tudo: {e:#}"),
            }
        });
    }

    fn resume_all(&self) {
        match self.engine.resume_all() {
            Ok(n) => info!("{n} download(s) retomado(s) pela bandeja"),
            Err(e) => tracing::warn!("falha ao retomar tudo: {e:#}"),
        }
    }

    fn quit(&self) {
        info!("\"Sair\" escolhido na bandeja");
        self.shutdown.cancel();
    }
}

/// Link de arquivo copiado: oferece na janela (abrindo-a se estiver fechada).
#[cfg(windows)]
struct ClipboardActions(Engine);

#[cfg(windows)]
impl clipwatch::Handler for ClipboardActions {
    fn enabled(&self) -> bool {
        self.0.settings().clipboard_monitor
    }

    fn text_copied(&self, text: &str) {
        let Some(offer) = self.0.offer_clipboard(text) else {
            return;
        };
        info!("link copiado oferecido: {}", offer.file_name);
        if !server::ui_connected() {
            // A janela recebe a oferta assim que se conectar.
            rusc_core::window::open(&self.0);
        }
    }
}
