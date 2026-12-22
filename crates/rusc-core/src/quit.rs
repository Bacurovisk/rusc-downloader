//! `rusc-core --quit`: encerra o núcleo em execução e espera ele terminar.
//! Usado pelo instalador antes de trocar ou apagar os executáveis.

use rusc_ipc::transport::{self, ClientStream};
use rusc_ipc::{Request, RequestEnvelope, ServerMessage, read_message, write_message};
use std::io;
use std::process::ExitCode;
use std::time::Duration;

/// O núcleo ainda salva o progresso depois de receber o pedido.
const TIMEOUT: Duration = Duration::from_secs(20);

const NOT_RUNNING: u8 = 3;

pub fn run() -> ExitCode {
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => return failed(&e),
    };
    rt.block_on(async {
        let stream = match transport::connect().await {
            Ok(s) => s,
            Err(e) if is_absent(&e) => return ExitCode::from(NOT_RUNNING),
            Err(e) => return failed(&e),
        };
        match tokio::time::timeout(TIMEOUT, shut_down(stream)).await {
            Ok(Ok(())) => ExitCode::SUCCESS,
            Ok(Err(e)) => failed(&e),
            Err(_) => failed(&"o núcleo não encerrou a tempo"),
        }
    })
}

fn failed(e: &dyn std::fmt::Display) -> ExitCode {
    eprintln!("rusc-core --quit: {e}");
    ExitCode::FAILURE
}

/// O canal não existe, ou (no Unix) sobrou de um núcleo que já terminou.
fn is_absent(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
    )
}

async fn shut_down(stream: ClientStream) -> io::Result<()> {
    // Antes do pedido: depois dele o processo pode sumir a qualquer momento.
    #[cfg(windows)]
    let process = process::Core::of(&stream)?;

    let (mut reader, mut writer) = tokio::io::split(stream);
    let request = RequestEnvelope {
        id: 1,
        request: Request::Shutdown,
    };
    write_message(&mut writer, &request)
        .await
        .map_err(io::Error::other)?;
    // O núcleo fecha a conexão ao sair (com erro ou não, dá no mesmo).
    while let Ok(Some(_)) = read_message::<_, ServerMessage>(&mut reader).await {}

    #[cfg(windows)]
    while !process.has_exited()? {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Ok(())
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod process {
    use super::{ClientStream, io};
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };

    /// O processo do núcleo que está do outro lado do pipe.
    pub struct Core(OwnedHandle);

    impl Core {
        pub fn of(stream: &ClientStream) -> io::Result<Self> {
            let mut pid = 0;
            // SAFETY: o pipe está aberto e `pid` vive durante a chamada.
            if unsafe { GetNamedPipeServerProcessId(stream.as_raw_handle(), &mut pid) } == 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: função sem ponteiros; o retorno nulo é tratado abaixo.
            let raw = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
            if raw.is_null() {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: handle válido, recém-aberto e só nosso.
            Ok(Self(unsafe { OwnedHandle::from_raw_handle(raw) }))
        }

        pub fn has_exited(&self) -> io::Result<bool> {
            // SAFETY: o handle está aberto; prazo zero só consulta.
            match unsafe { WaitForSingleObject(self.0.as_raw_handle(), 0) } {
                WAIT_OBJECT_0 => Ok(true),
                WAIT_TIMEOUT => Ok(false),
                _ => Err(io::Error::last_os_error()),
            }
        }
    }
}
