//! Conversa entre o núcleo e o `rusc-plugin`, que roda o código de um plugin.
//!
//! Um JSON por linha, pelo stdin/stdout. O núcleo manda uma [`Call`]; o
//! executor responde com [`Message`]s até [`Message::Done`] ou
//! [`Message::Failed`]. A cada [`Message::Fetch`] o núcleo devolve um
//! [`FetchReply`]: o plugin nunca acessa a rede por conta própria.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Função do plugin a chamar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hook {
    /// Um link de um site declarado foi adicionado.
    OnAdd,
    /// Um download terminou.
    OnFinish,
}

impl Hook {
    /// Nome da função na tabela que o plugin devolve.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OnAdd => "on_add",
            Self::OnFinish => "on_finish",
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Call {
    pub code: String,
    pub hook: Hook,
    pub arg: serde_json::Value,
    pub settings: BTreeMap<String, String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Message {
    Fetch(Fetch),
    /// Texto para o log do núcleo.
    Log {
        text: String,
    },
    /// Terminou; `value` é o que a função devolveu.
    Done {
        value: serde_json::Value,
    },
    Failed {
        message: String,
    },
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Fetch {
    pub url: String,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// Com corpo é `POST`; sem, `GET`.
    #[serde(default)]
    pub body: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FetchReply {
    Ok { status: u16, body: String },
    Error { message: String },
}
