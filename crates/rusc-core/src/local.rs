//! Conexão local da extensão, usada na cópia da Microsoft Store.
//!
//! Dentro do pacote da loja o Rusc não consegue se registrar nos navegadores,
//! então a extensão fala com ele por HTTP em `127.0.0.1`. A porta só abre
//! depois que o usuário conecta um navegador:
//!
//! 1. A extensão sorteia uma chave e abre `rusc://pair?key=...&browser=...`.
//!    O Windows entrega o link ao Rusc, que pergunta se pode. A chave nunca
//!    passa pela porta.
//! 2. `POST /hello`: o Rusc prova que conhece a chave e dá um número de uso
//!    único. Assim, outro programa que esteja nessa porta não recebe nada.
//! 3. `POST /call`: o pedido, assinado com a chave e com esse número.
//!
//! As provas são HMAC-SHA256 e incluem a porta, para um programa em outra porta
//! não poder repassar a prova do Rusc como se fosse dele. O formato está em
//! `extension/local.js`: mudar os dois juntos.

use crate::{Engine, server};
use anyhow::{Result, ensure};
use hmac::{Hmac, KeyInit, Mac};
use rusc_i18n::t;
use rusc_ipc::extension::{CHROME_STORE_ID, EDGE_STORE_ID, EXTENSION_ID, allowed};
use rusc_ipc::{Event, RequestEnvelope, ServerMessage};
use serde::Deserialize;
use serde_json::json;
use sha2::Sha256;
use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, broadcast::error::RecvError};
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

/// Portas possíveis (as mesmas de `extension/local.js`). São várias porque
/// todos os usuários do PC dividem o mesmo `127.0.0.1`.
pub const PORTS: [u16; 4] = [47600, 47601, 47602, 47603];

/// Navegadores conectados ao mesmo tempo; o mais antigo dá lugar ao novo.
const MAX_KEYS: usize = 16;
const MAX_CONNECTIONS: usize = 32;
const MAX_HEAD: usize = 16 * 1024;
/// Folga de sobra para um link com todos os cookies do site.
const MAX_BODY: usize = 1024 * 1024;
const MAX_NONCES: usize = 256;
const NONCE_TTL: Duration = Duration::from_secs(30);
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(15);
/// Quanto esperar para tentar de novo se todas as portas estiverem ocupadas.
const RETRY: Duration = Duration::from_secs(30);

/// Pedido de conexão de um navegador, à espera do usuário.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pairing {
    key: String,
    browser: &'static str,
}

impl Pairing {
    /// `browser` vem de fora: só nomes conhecidos aparecem na pergunta.
    pub fn new(key: &str, browser: &str) -> Result<Self> {
        ensure!(
            key.len() == 32 && key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
            t!("link de conexão inválido")
        );
        Ok(Self {
            key: key.to_owned(),
            browser: match browser {
                "chrome" => "Chrome",
                "edge" => "Edge",
                "brave" => "Brave",
                "firefox" => "Firefox",
                _ => "",
            },
        })
    }

    /// Lê `rusc://pair?key=...&browser=...`. Qualquer site pode abrir um link
    /// desses: ele só serve para fazer a pergunta ao usuário.
    pub fn from_link(link: &str) -> Option<Self> {
        let rest = link.strip_prefix("rusc://pair")?;
        let query = rest.strip_prefix('/').unwrap_or(rest).strip_prefix('?')?;
        let get = |name: &str| {
            query
                .split('&')
                .filter_map(|p| p.split_once('='))
                .find_map(|(k, v)| (k == name).then_some(v))
        };
        Self::new(get("key")?, get("browser").unwrap_or_default()).ok()
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    /// Nome para mostrar; vazio se for desconhecido.
    pub fn browser(&self) -> &str {
        self.browser
    }
}

impl Engine {
    /// Esta extensão já está autorizada e a captura está ligada?
    pub fn is_paired(&self, pairing: &Pairing) -> Result<bool> {
        Ok(
            self.settings().browser_capture
                && self.local_keys()?.iter().any(|k| k == pairing.key()),
        )
    }

    /// Autoriza a extensão. Chamar só depois do "sim" do usuário.
    pub fn pair(&self, pairing: &Pairing) -> Result<()> {
        let mut keys = self.local_keys()?;
        keys.retain(|k| k != pairing.key());
        keys.push(pairing.key.clone());
        let extra = keys.len().saturating_sub(MAX_KEYS);
        self.save_local_keys(&keys[extra..])?;
        // O aviso de configurações mudadas também faz a porta abrir.
        self.set_settings(rusc_ipc::SettingsPatch {
            browser_capture: Some(true),
            ..Default::default()
        })?;
        Ok(())
    }
}

/// Mantém a porta aberta enquanto a captura estiver ligada e houver algum
/// navegador conectado.
pub async fn run(engine: Engine, shutdown: CancellationToken) {
    let mut events = engine.subscribe();
    let mut serving: Option<CancellationToken> = None;
    loop {
        let wanted = engine.settings().browser_capture
            && engine.local_keys().is_ok_and(|keys| !keys.is_empty());
        if !wanted {
            if let Some(stop) = serving.take() {
                stop.cancel();
                info!("captura pela conexão local desligada");
            }
        } else if serving.is_none() {
            match bind().await {
                Some((listener, port)) => {
                    info!("captura pela conexão local ligada na porta {port}");
                    let stop = shutdown.child_token();
                    tokio::spawn(serve(engine.clone(), listener, port, stop.clone()));
                    serving = Some(stop);
                }
                None => warn!("conexão local: todas as portas estão ocupadas"),
            }
        }
        let retry = wanted && serving.is_none();
        loop {
            tokio::select! {
                () = shutdown.cancelled() => return,
                () = tokio::time::sleep(RETRY), if retry => break,
                event = events.recv() => match event {
                    Ok(Event::SettingsChanged { .. }) | Err(RecvError::Lagged(_)) => break,
                    Ok(_) => {}
                    Err(RecvError::Closed) => return,
                },
            }
        }
    }
}

async fn bind() -> Option<(TcpListener, u16)> {
    for port in PORTS {
        match TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await {
            Ok(listener) => return Some((listener, port)),
            Err(e) => debug!("porta {port}: {e}"),
        }
    }
    None
}

/// Atende até `stop` disparar.
pub async fn serve(engine: Engine, listener: TcpListener, port: u16, stop: CancellationToken) {
    let ctx = Arc::new(Context {
        engine,
        port,
        nonces: Mutex::default(),
        stop,
    });
    let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        let conn = tokio::select! {
            () = ctx.stop.cancelled() => return,
            conn = listener.accept() => conn,
        };
        let stream = match conn {
            Ok((stream, _)) => stream,
            Err(e) => {
                warn!("conexão local: {e}");
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            }
        };
        let Ok(slot) = slots.clone().try_acquire_owned() else {
            continue; // cheio: fecha a conexão
        };
        let ctx = ctx.clone();
        tokio::spawn(async move {
            let _slot = slot;
            tokio::select! {
                () = ctx.stop.cancelled() => {}
                done = tokio::time::timeout(CONNECTION_TIMEOUT, ctx.answer(stream)) => {
                    if let Ok(Err(e)) = done {
                        debug!("conexão local: {e}");
                    }
                }
            }
        });
    }
}

struct Context {
    engine: Engine,
    port: u16,
    /// Números de uso único entregues e ainda não usados.
    nonces: Mutex<HashMap<String, Instant>>,
    stop: CancellationToken,
}

/// Código de erro HTTP. O motivo não vai na resposta.
type Refusal = u16;

#[derive(Deserialize)]
struct Hello {
    key_id: String,
    nonce: String,
}

#[derive(Deserialize)]
struct Call {
    key_id: String,
    nonce: String,
    payload: String,
    mac: String,
}

impl Context {
    /// Um pedido por conexão.
    async fn answer(&self, mut stream: TcpStream) -> std::io::Result<()> {
        let (status, body) = match self.reply(&mut stream).await? {
            Ok(body) => (200, body),
            Err(status) => (status, String::new()),
        };
        let head = format!(
            "HTTP/1.1 {status} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
             Cache-Control: no-store\r\nConnection: close\r\n\r\n",
            if status == 200 { "OK" } else { "Refused" },
            body.len()
        );
        stream.write_all(head.as_bytes()).await?;
        stream.write_all(body.as_bytes()).await?;
        stream.shutdown().await
    }

    async fn reply(&self, stream: &mut TcpStream) -> std::io::Result<Result<String, Refusal>> {
        let mut buf = Vec::with_capacity(4096);
        let end = loop {
            if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break i + 4;
            }
            if buf.len() > MAX_HEAD {
                return Ok(Err(431));
            }
            if stream.read_buf(&mut buf).await? == 0 {
                return Err(std::io::ErrorKind::UnexpectedEof.into());
            }
        };
        let (path, len) = match check_head(&buf[..end], self.port) {
            Ok(ok) => ok,
            Err(status) => return Ok(Err(status)),
        };
        while buf.len() < end + len {
            if stream.read_buf(&mut buf).await? == 0 {
                return Err(std::io::ErrorKind::UnexpectedEof.into());
            }
        }
        let body = &buf[end..end + len];
        Ok(match path.as_str() {
            "/hello" => self.hello(body),
            "/call" => self.call(body).await,
            _ => Err(404),
        })
    }

    fn hello(&self, body: &[u8]) -> Result<String, Refusal> {
        let req: Hello = serde_json::from_slice(body).map_err(|_| 400u16)?;
        let key = self.key(&req.key_id)?;
        let nonce = random_hex()?;
        {
            let mut nonces = self.nonces.lock().unwrap_or_else(|e| e.into_inner());
            nonces.retain(|_, at| at.elapsed() < NONCE_TTL);
            if nonces.len() >= MAX_NONCES {
                return Err(503);
            }
            nonces.insert(nonce.clone(), Instant::now());
        }
        let port = self.port.to_string();
        let proof = hex(&mac(&key, &["server", &req.nonce, &nonce, &port])
            .finalize()
            .into_bytes());
        Ok(json!({ "nonce": nonce, "proof": proof }).to_string())
    }

    async fn call(&self, body: &[u8]) -> Result<String, Refusal> {
        let req: Call = serde_json::from_slice(body).map_err(|_| 400u16)?;
        let key = self.key(&req.key_id)?;
        let given = unhex(&req.mac).ok_or(401u16)?;
        let port = self.port.to_string();
        mac(&key, &["client", &req.nonce, &req.payload, &port])
            .verify_slice(&given)
            .map_err(|_| 401u16)?;
        // Só depois da assinatura, para ninguém gastar o número de outro.
        let issued = self
            .nonces
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&req.nonce);
        if issued.is_none_or(|at| at.elapsed() >= NONCE_TTL) {
            return Err(401);
        }
        let reply = match serde_json::from_str::<RequestEnvelope>(&req.payload) {
            Err(e) => ServerMessage::err(0, t!("pedido inválido: {e}", e)),
            Ok(env) if !allowed(&env.request) => {
                ServerMessage::err(env.id, t!("método não permitido para a extensão"))
            }
            // A extensão não pode encerrar o núcleo: este aviso nunca é usado.
            Ok(env) => server::dispatch(&self.engine, env.id, env.request, &self.stop).await,
        };
        serde_json::to_string(&reply).map_err(|_| 500)
    }

    /// Chave autorizada com este identificador.
    fn key(&self, id: &str) -> Result<Vec<u8>, Refusal> {
        self.engine
            .local_keys()
            .map_err(|_| 500u16)?
            .iter()
            .filter_map(|k| unhex(k))
            .find(|k| key_id(k) == id)
            .ok_or(401)
    }
}

/// Confere o cabeçalho e devolve o caminho e o tamanho do corpo.
fn check_head(head: &[u8], port: u16) -> Result<(String, usize), Refusal> {
    let mut headers = [httparse::EMPTY_HEADER; 64];
    let mut req = httparse::Request::new(&mut headers);
    if !req.parse(head).is_ok_and(|s| s.is_complete()) {
        return Err(400);
    }
    let get = |name: &str| {
        req.headers
            .iter()
            .find(|h| h.name.eq_ignore_ascii_case(name))
            .and_then(|h| std::str::from_utf8(h.value).ok())
    };
    // Um site pode apontar o próprio domínio para 127.0.0.1; o Host denuncia.
    if get("host") != Some(format!("127.0.0.1:{port}").as_str()) {
        return Err(421);
    }
    if !get("origin").is_some_and(origin_allowed) {
        return Err(403);
    }
    if req.method != Some("POST") {
        return Err(405);
    }
    let len = get("content-length")
        .and_then(|v| v.parse::<usize>().ok())
        .ok_or(411u16)?;
    if len > MAX_BODY {
        return Err(413);
    }
    Ok((req.path.unwrap_or_default().to_owned(), len))
}

/// O navegador não deixa um site escolher o `Origin`. No Firefox cada
/// instalação tem um endereço próprio, então ali quem decide é a chave.
fn origin_allowed(origin: &str) -> bool {
    match origin.split_once("://") {
        Some(("chrome-extension", id)) => {
            [CHROME_STORE_ID, EDGE_STORE_ID, EXTENSION_ID].contains(&id)
        }
        Some(("moz-extension", _)) => true,
        _ => false,
    }
}

/// HMAC das partes, cada uma precedida do tamanho para não se misturarem.
fn mac(key: &[u8], parts: &[&str]) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("o HMAC aceita qualquer tamanho");
    for part in parts {
        mac.update(&(part.len() as u32).to_be_bytes());
        mac.update(part.as_bytes());
    }
    mac
}

/// Diz qual chave usar, sem revelá-la.
fn key_id(key: &[u8]) -> String {
    hex(&mac(key, &["id"]).finalize().into_bytes()[..8])
}

fn random_hex() -> Result<String, Refusal> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| 500u16)?;
    Ok(hex(&bytes))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "000102030405060708090a0b0c0d0e0f";

    #[test]
    fn reads_only_valid_links() {
        let link = format!("rusc://pair?key={KEY}&browser=edge");
        let p = Pairing::from_link(&link).unwrap();
        assert_eq!((p.key(), p.browser()), (KEY, "Edge"));
        // O Windows pode acrescentar a barra.
        let link = format!("rusc://pair/?browser=%22oi%22&key={KEY}");
        assert_eq!(Pairing::from_link(&link).unwrap().browser(), "");
        for bad in [
            "rusc://pair".to_owned(),
            "rusc://pair?key=".to_owned(),
            format!("rusc://pair?key={}", KEY.to_uppercase()),
            format!("rusc://pair?key={KEY}00"),
            format!("rusc://open?key={KEY}"),
            format!("https://pair?key={KEY}"),
        ] {
            assert_eq!(Pairing::from_link(&bad), None, "{bad}");
        }
    }

    /// Os mesmos valores estão em `extension/test/local.test.mjs`.
    #[test]
    fn same_proofs_as_the_extension() {
        let key = unhex(KEY).unwrap();
        assert_eq!(key_id(&key), "13b3c45c76d4a6f4");
        let m = mac(&key, &["client", "ab", "{\"é\":1}", "47600"]);
        assert_eq!(
            hex(&m.finalize().into_bytes()),
            "1119c65934f571955fdf8b6d60a51ad803145974e05168c1e2471cccb4a8986f"
        );
    }

    #[test]
    fn head_rules() {
        let head = |method: &str, host: &str, origin: &str, len: &str| {
            let text = format!(
                "{method} /hello HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nContent-Length: {len}\r\n\r\n"
            );
            check_head(text.as_bytes(), 47600)
        };
        let ours = format!("chrome-extension://{CHROME_STORE_ID}");
        let host = "127.0.0.1:47600";
        assert_eq!(head("POST", host, &ours, "2"), Ok(("/hello".into(), 2)));
        assert!(head("POST", host, "moz-extension://0b3ed1ef", "2").is_ok());
        assert_eq!(head("POST", "mal.example:47600", &ours, "2"), Err(421));
        assert_eq!(head("POST", "127.0.0.1:47601", &ours, "2"), Err(421));
        assert_eq!(head("POST", host, "https://mal.example", "2"), Err(403));
        assert_eq!(head("POST", host, "null", "2"), Err(403));
        let other = format!("chrome-extension://{}", "a".repeat(32));
        assert_eq!(head("POST", host, &other, "2"), Err(403));
        assert_eq!(head("GET", host, &ours, "2"), Err(405));
        assert_eq!(head("POST", host, &ours, "x"), Err(411));
        assert_eq!(head("POST", host, &ours, "9999999"), Err(413));
    }
}
