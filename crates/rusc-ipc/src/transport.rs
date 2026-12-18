//! Transporte local entre processos.
//!
//! * Windows: named pipe `\\.\pipe\rusc-downloader` (só clientes locais).
//! * Outros sistemas: socket Unix no diretório temporário (apenas para
//!   desenvolvimento e testes; o produto é só para Windows).

use std::io;

#[cfg(windows)]
pub use windows_impl::*;

#[cfg(unix)]
pub use unix_impl::*;

#[cfg(windows)]
mod windows_impl {
    use super::io;
    use std::time::Duration;
    use tokio::net::windows::named_pipe::{
        ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions,
    };

    pub const PIPE_NAME: &str = r"\\.\pipe\rusc-downloader";

    /// Código Win32 `ERROR_PIPE_BUSY`.
    const ERROR_PIPE_BUSY: i32 = 231;

    pub type ServerStream = NamedPipeServer;
    pub type ClientStream = NamedPipeClient;

    /// Lado servidor: aceita conexões em sequência, sempre deixando uma
    /// instância do pipe pronta para o próximo cliente.
    pub struct Listener {
        next: NamedPipeServer,
    }

    impl Listener {
        /// Cria o pipe. Falha se outro núcleo já estiver rodando
        /// (`first_pipe_instance`), o que garante instância única.
        pub fn bind() -> io::Result<Self> {
            let next = ServerOptions::new()
                .first_pipe_instance(true)
                .reject_remote_clients(true)
                .create(PIPE_NAME)?;
            Ok(Self { next })
        }

        pub async fn accept(&mut self) -> io::Result<ServerStream> {
            self.next.connect().await?;
            let new_instance = ServerOptions::new()
                .reject_remote_clients(true)
                .create(PIPE_NAME)?;
            Ok(std::mem::replace(&mut self.next, new_instance))
        }
    }

    /// Conecta ao núcleo. Espera um pouco se todas as instâncias estiverem ocupadas.
    pub async fn connect() -> io::Result<ClientStream> {
        for _ in 0..50 {
            match ClientOptions::new().open(PIPE_NAME) {
                Ok(c) => return Ok(c),
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) => {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::new(io::ErrorKind::TimedOut, "pipe ocupado"))
    }
}

#[cfg(unix)]
mod unix_impl {
    use super::io;
    use std::path::PathBuf;
    use tokio::net::{UnixListener, UnixStream};

    pub type ServerStream = UnixStream;
    pub type ClientStream = UnixStream;

    /// Caminho do socket (pode ser trocado por `RUSC_SOCKET` em testes).
    pub fn socket_path() -> PathBuf {
        std::env::var_os("RUSC_SOCKET")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("rusc-downloader.sock"))
    }

    pub struct Listener {
        inner: UnixListener,
    }

    impl Listener {
        pub fn bind() -> io::Result<Self> {
            let path = socket_path();
            if path.exists() {
                if std::os::unix::net::UnixStream::connect(&path).is_ok() {
                    return Err(io::Error::new(
                        io::ErrorKind::AddrInUse,
                        "o núcleo já está em execução",
                    ));
                }
                std::fs::remove_file(&path)?;
            }
            Ok(Self {
                inner: UnixListener::bind(path)?,
            })
        }

        pub async fn accept(&mut self) -> io::Result<ServerStream> {
            Ok(self.inner.accept().await?.0)
        }
    }

    pub async fn connect() -> io::Result<ClientStream> {
        UnixStream::connect(socket_path()).await
    }
}
