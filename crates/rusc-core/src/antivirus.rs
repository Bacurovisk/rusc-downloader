//! Qual antivírus está ativo, segundo a Central de Segurança do Windows.
//!
//! Quando outro antivírus assume a proteção, o Windows desliga o Defender e o
//! `MpCmdRun.exe` só devolve erro: não adianta oferecer a verificação com ele.

/// Um antivírus registrado no Windows.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Product {
    name: String,
    on: bool,
}

/// Nome do antivírus que tomou o lugar do Defender. `None` se o Defender está
/// ativo, se não há nenhum ativo ou se não deu para saber (nesses casos vale
/// tentar o Defender, que explica o próprio erro).
pub async fn replacing_defender() -> Option<String> {
    // COM bloqueia; fica fora das threads assíncronas.
    let products = tokio::task::spawn_blocking(products).await.ok()?;
    replacement(products)
}

fn replacement(products: Vec<Product>) -> Option<String> {
    // O nome registrado varia ("Windows Defender", "Microsoft Defender Antivirus").
    let is_defender = |p: &Product| p.name.contains("Defender");
    if products.iter().any(|p| p.on && is_defender(p)) {
        return None;
    }
    products.into_iter().find(|p| p.on).map(|p| p.name)
}

#[cfg(windows)]
fn products() -> Vec<Product> {
    security_center::list().unwrap_or_else(|e| {
        // Ex.: o Windows Server não tem a Central de Segurança.
        tracing::debug!("antivírus do PC desconhecido: {e}");
        Vec::new()
    })
}

#[cfg(not(windows))]
fn products() -> Vec<Product> {
    Vec::new()
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod security_center {
    use super::Product;
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::System::SecurityCenter::{
        IWSCProductList, WSC_SECURITY_PRODUCT_STATE_ON, WSC_SECURITY_PROVIDER_ANTIVIRUS,
        WSCProductList,
    };

    pub fn list() -> windows::core::Result<Vec<Product>> {
        let _com = crate::com::Com::new()?;
        // SAFETY: COM está ligado nesta thread; os objetos são liberados antes
        // de `_com`.
        unsafe {
            let list: IWSCProductList =
                CoCreateInstance(&WSCProductList, None, CLSCTX_INPROC_SERVER)?;
            list.Initialize(WSC_SECURITY_PROVIDER_ANTIVIRUS)?;
            let count = u32::try_from(list.Count()?).unwrap_or(0);
            (0..count)
                .map(|i| {
                    let product = list.get_Item(i)?;
                    Ok(Product {
                        name: product.ProductName()?.to_string(),
                        on: product.ProductState()? == WSC_SECURITY_PRODUCT_STATE_ON,
                    })
                })
                .collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(products: &[(&str, bool)]) -> Option<String> {
        let list = products.iter().map(|&(name, on)| Product {
            name: name.into(),
            on,
        });
        replacement(list.collect())
    }

    #[test]
    fn finds_who_replaced_the_defender() {
        let both = [("Kaspersky", true), ("Windows Defender", false)];
        assert_eq!(find(&both).as_deref(), Some("Kaspersky"));
        assert_eq!(
            find(&[("Kaspersky", true), ("Windows Defender", true)]),
            None
        );
        // Licença vencida: o Windows religa o Defender.
        assert_eq!(
            find(&[("Kaspersky", false), ("Windows Defender", true)]),
            None
        );
        assert_eq!(find(&[("Windows Defender", false)]), None);
        assert_eq!(find(&[]), None);
    }

    #[cfg(windows)]
    #[test]
    fn asks_windows_without_crashing() {
        let _ = products();
    }
}
