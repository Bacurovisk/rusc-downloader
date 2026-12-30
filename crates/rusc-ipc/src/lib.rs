//! Protocolo de comunicação do Rusc Downloader.
//!
//! O núcleo (`rusc-core`) é o único dono do estado. A interface (`rusc-ui`) e,
//! a partir da v0.2, a extensão do navegador (via *native messaging*) falam com
//! ele usando **o mesmo formato de mensagem**:
//!
//! * cada mensagem é um JSON UTF-8;
//! * precedida de um `u32` *little-endian* com o tamanho em bytes
//!   (exatamente o enquadramento do native messaging do Chrome/Edge/Firefox).
//!
//! No Windows o transporte é um named pipe local (`\\.\pipe\rusc-downloader`).
//! Em outros sistemas (só para desenvolvimento) usamos um socket Unix.

pub mod app;
pub mod extension;
pub mod frame;
pub mod plugin;
pub mod protocol;
pub mod transport;

pub use frame::{FrameError, MAX_FRAME_LEN, read_message, write_message};
pub use protocol::*;
