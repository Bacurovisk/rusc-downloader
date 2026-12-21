//! Programas externos (yt-dlp) sem janela de console e sem deixar órfãos.
//!
//! O yt-dlp inicia outros processos (ffmpeg, Deno). No Windows, encerrar só o
//! primeiro deixaria os demais rodando; por isso todos ficam num *Job Object*
//! que o sistema encerra junto, inclusive se o próprio núcleo cair.

use std::io;
use std::path::Path;
use std::process::Stdio;
use tokio::process::{Child, Command};

/// Comando pronto para rodar em segundo plano, com as saídas capturadas.
pub fn command(exe: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    cmd
}

/// Encerra o processo e todos os que ele iniciou quando for descartado.
pub struct Tree {
    #[cfg(windows)]
    _job: job::Job,
}

impl Tree {
    /// Encerra tudo agora (fechar o Job Object já faz isso).
    pub fn kill(self) {}
}

/// Inicia o comando já preso à sua [`Tree`].
pub fn spawn(cmd: &mut Command) -> io::Result<(Child, Tree)> {
    #[cfg(windows)]
    {
        let job = job::Job::new()?;
        let child = cmd.spawn()?;
        // Sem handle, o processo já terminou: não há o que prender.
        if let Some(handle) = child.raw_handle() {
            job.assign(handle)?;
        }
        Ok((child, Tree { _job: job }))
    }
    #[cfg(not(windows))]
    {
        Ok((cmd.spawn()?, Tree {}))
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod job {
    use std::io;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };

    /// Job Object que encerra os processos dele ao ser fechado.
    pub struct Job(OwnedHandle);

    impl Job {
        pub fn new() -> io::Result<Self> {
            // SAFETY: ponteiros nulos são aceitos (sem nome, segurança padrão).
            let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if raw.is_null() {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: handle válido, recém-criado e só nosso.
            let job = Self(unsafe { OwnedHandle::from_raw_handle(raw) });
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            // SAFETY: `info` é do tipo que esta classe exige e vive até o fim da chamada.
            let ok = unsafe {
                SetInformationJobObject(
                    job.0.as_raw_handle(),
                    JobObjectExtendedLimitInformation,
                    (&raw const info).cast(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                )
            };
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(job)
        }

        pub fn assign(&self, process: RawHandle) -> io::Result<()> {
            // SAFETY: os dois handles estão abertos durante a chamada.
            if unsafe { AssignProcessToJobObject(self.0.as_raw_handle(), process) } == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }
    }
}
