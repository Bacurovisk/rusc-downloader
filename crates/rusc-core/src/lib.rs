//! Núcleo do Rusc Downloader.
//!
//! * [`clipboard`]: decide se um texto copiado é um link de arquivo a oferecer.
//! * [`engine::Engine`]: fila, agendamento e execução dos downloads.
//! * [`store::Store`]: estado persistente em SQLite (modo WAL).
//! * [`segment`]: divisão do arquivo em partes para multi-conexão.
//! * [`ratelimit::RateLimiter`]: limite global de velocidade.
//! * [`server`]: atende clientes (interface, extensão) pelo protocolo `rusc-ipc`.
//! * [`video`]: vídeos pelo yt-dlp; [`tools`]: obtém o yt-dlp, o ffmpeg e o Deno.
//! * [`proc`]: programas externos sem console e sem deixar órfãos.
//! * [`window`]: abre ou traz para a frente a janela (`rusc-ui`).
//! * [`icon`]: ícone da bandeja desenhado em código.

pub mod clipboard;
pub mod engine;
pub mod fileio;
pub mod http;
pub mod icon;
pub mod proc;
pub mod ratelimit;
pub mod segment;
pub mod server;
pub mod store;
pub mod tools;
pub mod video;
pub mod window;

pub use engine::Engine;
pub use store::Store;
