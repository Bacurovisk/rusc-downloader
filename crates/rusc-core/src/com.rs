//! COM ligado na thread atual, para as poucas APIs do Windows que o exigem.
#![allow(unsafe_code)]

use std::marker::PhantomData;
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};

/// COM ligado nesta thread enquanto existir (por isso não pode ir para outra).
pub struct Com(PhantomData<*const ()>);

impl Com {
    pub fn new() -> windows::core::Result<Self> {
        // SAFETY: sem ponteiros; o `Drop` faz o par com `CoUninitialize`.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.ok()?;
        Ok(Self(PhantomData))
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: só existe depois de um `CoInitializeEx` bem-sucedido.
        unsafe { CoUninitialize() }
    }
}
