//! Núcleo do Rusc Downloader.
//!
//! * [`antivirus`]: qual antivírus está ativo no PC.
//! * [`clipboard`]: decide se um texto copiado é um link de arquivo a oferecer.
//! * [`engine::Engine`]: fila, agendamento e execução dos downloads.
//! * [`store::Store`]: estado persistente em SQLite (modo WAL).
//! * [`segment`]: divisão do arquivo em partes para multi-conexão.
//! * [`ratelimit::RateLimiter`]: limite global de velocidade.
//! * [`server`]: atende clientes (interface, extensão) pelo protocolo `rusc-ipc`.
//! * [`video`]: vídeos pelo yt-dlp; [`tools`]: obtém o yt-dlp, o ffmpeg e o Deno.
//! * [`photos`]: fotos dos posts de redes sociais.
//! * [`update`]: versões novas do próprio Rusc, com assinatura conferida.
//! * [`mark`]: Mark-of-the-Web; [`defender`]: verificação com o Microsoft Defender.
//! * [`proc`]: programas externos sem console e sem deixar órfãos.
//! * [`power`]: suspende, hiberna ou desliga o PC quando uma fila termina.
//! * [`plugins`]: extensões em Lua, rodadas em outro processo (`rusc-plugin`).
//! * [`rules`]: regras automáticas (tipo e site do arquivo decidem a subpasta e a fila).
//! * [`window`]: abre ou traz para a frente a janela (`rusc-ui`).
//! * [`local`]: conexão local da extensão, usada na cópia da Microsoft Store.
//! * [`icon`]: ícone da bandeja desenhado em código.

pub mod antivirus;
pub mod clipboard;
#[cfg(windows)]
mod com;
pub mod defender;
pub mod engine;
pub mod facebook;
pub mod fileio;
pub mod http;
pub mod icon;
pub mod local;
pub mod mark;
pub mod photos;
pub mod plugins;
pub mod power;
pub mod proc;
pub mod ratelimit;
pub mod rules;
pub mod segment;
pub mod server;
pub mod store;
pub mod tools;
pub mod update;
pub mod video;
pub mod window;

pub use engine::Engine;
pub use store::Store;
