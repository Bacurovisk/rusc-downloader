//! Tipos das mensagens trocadas entre clientes e o núcleo.

use serde::{Deserialize, Serialize};

/// Versão do protocolo. Incrementar quando houver mudança incompatível.
pub const PROTOCOL_VERSION: u32 = 1;

/// Identificador de um download (chave primária no SQLite).
pub type DownloadId = i64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadStatus {
    Queued,
    Downloading,
    Paused,
    Completed,
    Failed,
}

impl DownloadStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Downloading => "downloading",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Failed => "failed",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "queued" => Self::Queued,
            "downloading" => Self::Downloading,
            "paused" => Self::Paused,
            "completed" => Self::Completed,
            "failed" => Self::Failed,
            _ => return None,
        })
    }

    /// O download ainda pode ser (re)iniciado pelo usuário.
    pub fn is_resumable_by_user(self) -> bool {
        matches!(self, Self::Paused | Self::Failed)
    }
}

/// Estado de um download como visto pelos clientes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DownloadInfo {
    pub id: DownloadId,
    pub url: String,
    /// Nome final do arquivo (vazio enquanto ainda não foi descoberto).
    pub file_name: String,
    /// Pasta de destino.
    pub dir: String,
    /// Tamanho total, se o servidor informou.
    pub total_size: Option<u64>,
    /// Bytes já gravados em disco.
    pub downloaded: u64,
    pub status: DownloadStatus,
    /// Velocidade atual em bytes/s (0 quando parado).
    pub speed: u64,
    /// Número de conexões configurado.
    pub connections: u32,
    /// O servidor aceita `Range` (dá para retomar e dividir em partes).
    pub resumable: bool,
    pub error: Option<String>,
    /// Segundos desde a época Unix.
    pub created_at: i64,
}

/// Pedido para adicionar um download.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AddDownload {
    pub url: String,
    /// Pasta de destino. `None` usa a pasta padrão das configurações.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    /// Nome do arquivo. `None` descobre pelo servidor/URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
    /// Conexões simultâneas. `None` usa o padrão das configurações.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connections: Option<u32>,
    /// Página de origem (enviado como `Referer`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub referrer: Option<String>,
    /// Cabeçalho `Cookie` do navegador (para links que exigem login).
    /// Fica só no banco local e é apagado quando o download termina.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cookies: Option<String>,
    /// `User-Agent` do navegador (alguns servidores só respondem a ele).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
    /// Adiciona pausado, sem entrar na fila.
    #[serde(default)]
    pub start_paused: bool,
}

/// Configurações globais do núcleo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub download_dir: String,
    /// Downloads ativos ao mesmo tempo (fila simples).
    pub max_concurrent: u32,
    /// Conexões por download quando o pedido não especifica.
    pub default_connections: u32,
    /// Limite global de velocidade em bytes/s. `0` = sem limite.
    pub speed_limit: u64,
}

/// Alteração parcial das configurações: só os campos presentes mudam.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SettingsPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_concurrent: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_connections: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed_limit: Option<u64>,
}

/// Pedido de um cliente. Formato JSON:
/// `{"id": 1, "method": "pause", "params": {"id": 7}}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Request {
    /// Primeira mensagem de cada conexão.
    Hello {
        client: String,
        protocol: u32,
    },
    Add(AddDownload),
    List,
    Pause {
        id: DownloadId,
    },
    Resume {
        id: DownloadId,
    },
    /// Remove da lista; `delete_file` apaga também o arquivo (parcial ou final).
    Remove {
        id: DownloadId,
        #[serde(default)]
        delete_file: bool,
    },
    /// "Atualizar link": troca a URL de um download (ex.: link expirado)
    /// mantendo o progresso, desde que o arquivo seja o mesmo.
    RefreshUrl {
        id: DownloadId,
        url: String,
    },
    GetSettings,
    SetSettings(SettingsPatch),
    /// Mostra a janela (abre `rusc-ui` se nenhuma estiver conectada).
    ShowWindow,
    /// Encerra o núcleo (salvando o progresso).
    Shutdown,
}

/// Envelope de pedido com o identificador de correlação.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RequestEnvelope {
    pub id: u64,
    #[serde(flatten)]
    pub request: Request,
}

/// Dados de uma resposta bem-sucedida.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResponseData {
    Hello {
        server_version: String,
        protocol: u32,
    },
    Download(DownloadInfo),
    Downloads(Vec<DownloadInfo>),
    Settings(Settings),
    Ok,
}

/// Notificações enviadas pelo núcleo sem pedido prévio.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    DownloadAdded {
        download: DownloadInfo,
    },
    DownloadUpdated {
        download: DownloadInfo,
    },
    DownloadRemoved {
        id: DownloadId,
    },
    SettingsChanged {
        settings: Settings,
    },
    /// Pede para a janela aparecer na frente (ex.: clique duplo no ícone da bandeja).
    ShowWindow,
    /// O núcleo está encerrando (ex.: "Sair" na bandeja); a janela deve fechar.
    ShuttingDown,
}

/// Mensagem do núcleo para o cliente.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ServerMessage {
    Response {
        id: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        data: Option<ResponseData>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    Event {
        event: Event,
    },
}

impl ServerMessage {
    pub fn ok(id: u64, data: ResponseData) -> Self {
        Self::Response {
            id,
            data: Some(data),
            error: None,
        }
    }

    pub fn err(id: u64, error: impl Into<String>) -> Self {
        Self::Response {
            id,
            data: None,
            error: Some(error.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_json_shape() {
        let env = RequestEnvelope {
            id: 3,
            request: Request::Pause { id: 7 },
        };
        let json = serde_json::to_string(&env).unwrap();
        assert_eq!(json, r#"{"id":3,"method":"pause","params":{"id":7}}"#);
        let back: RequestEnvelope = serde_json::from_str(&json).unwrap();
        assert_eq!(back, env);
    }

    #[test]
    fn unit_request_without_params() {
        let env: RequestEnvelope = serde_json::from_str(r#"{"id":1,"method":"list"}"#).unwrap();
        assert_eq!(env.request, Request::List);
    }

    #[test]
    fn add_with_defaults() {
        let env: RequestEnvelope = serde_json::from_str(
            r#"{"id":2,"method":"add","params":{"url":"https://example.com/a.zip"}}"#,
        )
        .unwrap();
        match env.request {
            Request::Add(a) => {
                assert_eq!(a.url, "https://example.com/a.zip");
                assert!(a.connections.is_none());
                assert!(!a.start_paused);
            }
            other => panic!("inesperado: {other:?}"),
        }
    }

    #[test]
    fn add_from_browser() {
        let env: RequestEnvelope = serde_json::from_str(
            r#"{"id":5,"method":"add","params":{"url":"https://ex.com/a.zip","referrer":"https://ex.com/","cookies":"s=1","user_agent":"Mozilla/5.0","file_name":"a.zip"}}"#,
        )
        .unwrap();
        let Request::Add(a) = env.request else {
            panic!("esperava add");
        };
        assert_eq!(a.cookies.as_deref(), Some("s=1"));
        assert_eq!(a.user_agent.as_deref(), Some("Mozilla/5.0"));
        assert_eq!(a.file_name.as_deref(), Some("a.zip"));
    }

    #[test]
    fn server_message_roundtrip() {
        let msgs = vec![
            ServerMessage::ok(1, ResponseData::Ok),
            ServerMessage::err(2, "falhou"),
            ServerMessage::Event {
                event: Event::DownloadRemoved { id: 9 },
            },
            ServerMessage::Event {
                event: Event::ShowWindow,
            },
            ServerMessage::Event {
                event: Event::ShuttingDown,
            },
        ];
        for m in msgs {
            let json = serde_json::to_string(&m).unwrap();
            let back: ServerMessage = serde_json::from_str(&json).unwrap();
            assert_eq!(back, m, "{json}");
        }
    }

    #[test]
    fn status_roundtrip() {
        for s in [
            DownloadStatus::Queued,
            DownloadStatus::Downloading,
            DownloadStatus::Paused,
            DownloadStatus::Completed,
            DownloadStatus::Failed,
        ] {
            assert_eq!(DownloadStatus::parse(s.as_str()), Some(s));
        }
    }
}
