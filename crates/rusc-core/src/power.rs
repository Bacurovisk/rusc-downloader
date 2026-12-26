//! Suspende, hiberna ou desliga o PC (ação ao terminar uma fila).
//!
//! Nada é forçado: ao desligar, um programa com trabalho não salvo pode segurar
//! o Windows, que mostra a tela "Este aplicativo está impedindo o desligamento".

use anyhow::Result;
use rusc_ipc::FinishAction;

/// Executa a ação. Ao suspender ou hibernar, só volta quando o PC acorda.
pub fn run(action: FinishAction) -> Result<()> {
    #[cfg(windows)]
    {
        windows::run(action)
    }
    #[cfg(not(windows))]
    {
        anyhow::bail!(rusc_i18n::t!(
            "{action} só funciona no Windows",
            action = format!("{action:?}")
        ))
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod windows {
    use anyhow::{Context, Result, bail};
    use rusc_i18n::t;
    use rusc_ipc::FinishAction;
    use std::io;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::Foundation::{ERROR_SUCCESS, GetLastError, LUID};
    use windows_sys::Win32::Security::{
        AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED,
        SE_SHUTDOWN_NAME, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Power::{
        GetPwrCapabilities, IsPwrHibernateAllowed, SYSTEM_POWER_CAPABILITIES, SetSuspendState,
    };
    use windows_sys::Win32::System::Shutdown::{
        EWX_POWEROFF, ExitWindowsEx, SHTDN_REASON_FLAG_PLANNED, SHTDN_REASON_MAJOR_APPLICATION,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_BROADCAST, PostMessageW, SC_MONITORPOWER, WM_SYSCOMMAND,
    };

    pub fn run(action: FinishAction) -> Result<()> {
        if action == FinishAction::Nothing {
            return Ok(());
        }
        allow_shutdown().with_context(|| t!("o Windows não deu permissão"))?;
        match action {
            FinishAction::Nothing => Ok(()),
            FinishAction::Sleep if modern_standby() => turn_display_off(),
            FinishAction::Sleep => suspend(false),
            FinishAction::Hibernate => {
                // SAFETY: função sem argumentos.
                if !unsafe { IsPwrHibernateAllowed() } {
                    bail!(t!("a hibernação está desativada neste PC"));
                }
                suspend(true)
            }
            FinishAction::Shutdown => {
                let reason = SHTDN_REASON_MAJOR_APPLICATION | SHTDN_REASON_FLAG_PLANNED;
                // SAFETY: função sem ponteiros.
                check(unsafe { ExitWindowsEx(EWX_POWEROFF, reason) } != 0)
            }
        }
    }

    fn check(ok: bool) -> Result<()> {
        if ok {
            Ok(())
        } else {
            Err(io::Error::last_os_error().into())
        }
    }

    fn suspend(hibernate: bool) -> Result<()> {
        // SAFETY: função sem ponteiros.
        check(unsafe { SetSuspendState(hibernate, false, false) })
    }

    /// O PC usa o modo de espera moderno (S0), comum em notebooks? Nele
    /// `SetSuspendState` recusa suspender (`ERROR_NOT_SUPPORTED`).
    fn modern_standby() -> bool {
        let mut caps = SYSTEM_POWER_CAPABILITIES::default();
        // SAFETY: `caps` é válida e exclusiva durante a chamada.
        unsafe { GetPwrCapabilities(&mut caps) && caps.AoAc }
    }

    /// No modo de espera moderno, desligar a tela é o que suspende o PC.
    fn turn_display_off() -> Result<()> {
        const OFF: isize = 2;
        // SAFETY: mensagem sem ponteiros, só enfileirada.
        check(
            unsafe { PostMessageW(HWND_BROADCAST, WM_SYSCOMMAND, SC_MONITORPOWER as usize, OFF) }
                != 0,
        )
    }

    /// Liga o privilégio de desligar: todo usuário tem, mas ele vem desativado.
    fn allow_shutdown() -> io::Result<()> {
        let mut raw = std::ptr::null_mut();
        let access = TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY;
        // SAFETY: `raw` recebe o handle; o do processo atual não precisa ser fechado.
        if unsafe { OpenProcessToken(GetCurrentProcess(), access, &mut raw) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: handle válido, recém-aberto e só nosso.
        let token = unsafe { OwnedHandle::from_raw_handle(raw) };
        let mut luid = LUID::default();
        // SAFETY: nome constante terminado em zero; `luid` vive durante a chamada.
        if unsafe { LookupPrivilegeValueW(std::ptr::null(), SE_SHUTDOWN_NAME, &mut luid) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let wanted = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            Privileges: [LUID_AND_ATTRIBUTES {
                Luid: luid,
                Attributes: SE_PRIVILEGE_ENABLED,
            }],
        };
        // SAFETY: `wanted` tem o único privilégio que declara; o estado
        // anterior não é pedido (ponteiros nulos).
        let (ok, code) = unsafe {
            let ok = AdjustTokenPrivileges(
                token.as_raw_handle(),
                0,
                &wanted,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            (ok, GetLastError())
        };
        // Pode "dar certo" sem conceder nada; o código de erro é que diz.
        if ok == 0 || code != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(code as i32));
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        /// Só o preparo: não mexe na energia do PC que roda os testes.
        #[test]
        fn privilege_and_capabilities() {
            super::allow_shutdown().unwrap();
            super::modern_standby();
        }
    }
}
