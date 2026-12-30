//! O que o Rusc aceita da extensão do navegador, venha pelo `rusc-host` ou
//! pela conexão local.

use crate::Request;

/// ID da extensão carregada sem empacotar a partir de `extension/`. É fixo
/// porque o `manifest.json` dela traz a chave pública (campo `key`).
pub const EXTENSION_ID: &str = "fpdmlbnfgnmbndknmipdohabmeohhjgo";

/// ID que a Chrome Web Store deu à extensão. Também vale no Edge e no Brave,
/// que instalam dessa loja.
pub const CHROME_STORE_ID: &str = "nolnkpgjmjgjnlchkjglelpeffgcedak";

/// ID que a loja do Edge deu à extensão.
pub const EDGE_STORE_ID: &str = "lpmcfpcfpfgjfpclnpebcanplohmamfk";

/// Só estes métodos podem vir do navegador. Uma página da web nunca fala
/// com o Rusc (só a extensão autorizada), mas mesmo assim a extensão não
/// precisa pausar, apagar ou encerrar nada.
pub fn allowed(req: &Request) -> bool {
    matches!(
        req,
        Request::Hello { .. } | Request::Add(_) | Request::ShowWindow
    )
}
