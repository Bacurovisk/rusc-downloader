//! Processo do núcleo: roda em segundo plano, guarda o estado e executa os
//! downloads. A janela (`rusc-ui`) é só um cliente e pode ser fechada à vontade.
//!
//! Variáveis de ambiente úteis no desenvolvimento:
//! * `RUST_LOG=debug` — mais detalhes no log;
//! * `RUSC_DATA_DIR=C:\pasta` — onde fica o banco `rusc.db`.

use anyhow::{Context, Result};
use rusc_core::{Engine, Store, http, server};
use rusc_ipc::transport::Listener;
use std::path::PathBuf;
use tokio_util::sync::CancellationToken;
use tracing::info;
use tracing_subscriber::EnvFilter;

fn data_dir() -> Result<PathBuf> {
    let dir = match std::env::var_os("RUSC_DATA_DIR") {
        Some(d) => PathBuf::from(d),
        None => dirs::data_local_dir()
            .context("pasta de dados do usuário não encontrada")?
            .join("Rusc Downloader"),
    };
    std::fs::create_dir_all(&dir)
        .with_context(|| format!("não foi possível criar {}", dir.display()))?;
    Ok(dir)
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    // Abre o canal antes de tudo: se outro núcleo já estiver rodando, sai aqui.
    let listener = Listener::bind()
        .context("não foi possível abrir o canal IPC (o núcleo já está em execução?)")?;

    let dir = data_dir()?;
    let store = Store::open(&dir.join("rusc.db"))?;
    let engine = Engine::new(store, http::build_client()?, Engine::default_settings())?;
    engine.start()?;
    info!("núcleo pronto (dados em {})", dir.display());

    let shutdown = CancellationToken::new();
    {
        let shutdown = shutdown.clone();
        tokio::spawn(async move {
            if tokio::signal::ctrl_c().await.is_ok() {
                info!("Ctrl+C recebido, encerrando...");
                shutdown.cancel();
            }
        });
    }

    server::serve(engine.clone(), listener, shutdown).await;
    engine.shutdown().await;
    info!("núcleo encerrado; progresso salvo");
    Ok(())
}
