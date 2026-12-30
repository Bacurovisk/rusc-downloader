//! Conexão local da extensão, de ponta a ponta por TCP.

use hmac::{Hmac, KeyInit, Mac};
use rusc_core::local::{self, Pairing};
use rusc_core::{Engine, Store, http};
use serde_json::{Value, json};
use sha2::Sha256;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;

const KEY: [u8; 16] = [7; 16];
const PROBE: Duration = Duration::from_millis(500);

fn mac(key: &[u8], parts: &[&str]) -> String {
    let mut m = Hmac::<Sha256>::new_from_slice(key).unwrap();
    for p in parts {
        m.update(&(p.len() as u32).to_be_bytes());
        m.update(p.as_bytes());
    }
    hex(&m.finalize().into_bytes())
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

async fn post(port: u16, path: &str, body: &Value) -> (u16, Value) {
    try_post(port, path, body).await.unwrap()
}

/// Dá erro se a porta estiver fechada ou fechar no meio da conversa.
async fn try_post(port: u16, path: &str, body: &Value) -> std::io::Result<(u16, Value)> {
    let body = body.to_string();
    let mut s = TcpStream::connect(("127.0.0.1", port)).await?;
    let text = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: moz-extension://x\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    s.write_all(text.as_bytes()).await?;
    let mut out = String::new();
    s.read_to_string(&mut out).await?;
    let (head, body) = out
        .split_once("\r\n\r\n")
        .ok_or(std::io::ErrorKind::UnexpectedEof)?;
    let status = head[9..12].parse().unwrap();
    Ok((status, serde_json::from_str(body).unwrap_or(Value::Null)))
}

fn call(key: &[u8], port: u16, nonce: &str, payload: &str) -> Value {
    json!({
        "key_id": &mac(key, &["id"])[..16],
        "nonce": nonce,
        "payload": payload,
        "mac": mac(key, &["client", nonce, payload, &port.to_string()]),
    })
}

#[tokio::test]
async fn only_a_paired_extension_gets_in() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::new(
        Store::open(&dir.path().join("rusc.db")).unwrap(),
        http::build_client().unwrap(),
        Engine::default_settings(),
    )
    .unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let stop = CancellationToken::new();
    tokio::spawn(local::serve(engine.clone(), listener, port, stop.clone()));
    let id = mac(&KEY, &["id"])[..16].to_owned();
    let hello = json!({ "key_id": id, "nonce": "abc" });

    // Ninguém conectado ainda.
    assert_eq!(post(port, "/hello", &hello).await.0, 401);
    let pairing = Pairing::new(&hex(&KEY), "chrome").unwrap();
    assert!(!engine.is_paired(&pairing).unwrap());
    // Sem quem pergunte ao usuário, o pedido é recusado.
    assert!(engine.ask_pairing(pairing.clone()).is_err());
    engine.pair(&pairing).unwrap();
    assert!(engine.is_paired(&pairing).unwrap());

    let (status, r) = post(port, "/hello", &hello).await;
    assert_eq!(status, 200);
    let nonce = r["nonce"].as_str().unwrap();
    let port_text = port.to_string();
    assert_eq!(
        r["proof"],
        mac(&KEY, &["server", "abc", nonce, &port_text]).as_str()
    );

    let payload = r#"{"id":5,"method":"hello","params":{"client":"ext","protocol":1}}"#;
    // Assinatura de outra porta, conteúdo trocado e número inventado.
    let mut bad = call(&KEY, port, nonce, payload);
    bad["mac"] = mac(&KEY, &["client", nonce, payload, "1"]).into();
    assert_eq!(post(port, "/call", &bad).await.0, 401);
    let mut bad = call(&KEY, port, nonce, payload);
    bad["payload"] = r#"{"id":5,"method":"show_window"}"#.into();
    assert_eq!(post(port, "/call", &bad).await.0, 401);
    let bad = call(&KEY, port, "00", payload);
    assert_eq!(post(port, "/call", &bad).await.0, 401);

    let good = call(&KEY, port, nonce, payload);
    let (status, r) = post(port, "/call", &good).await;
    assert_eq!(status, 200);
    assert_eq!(r["id"], 5);
    assert!(r["data"]["hello"]["server_version"].is_string());
    // O mesmo pedido não vale duas vezes.
    assert_eq!(post(port, "/call", &good).await.0, 401);

    // Autorizada, mas só para o que a extensão faz.
    let (_, r) = post(port, "/hello", &hello).await;
    let nonce = r["nonce"].as_str().unwrap();
    let (_, r) = post(
        port,
        "/call",
        &call(&KEY, port, nonce, r#"{"id":6,"method":"shutdown"}"#),
    )
    .await;
    assert!(r["error"].is_string());
    assert!(!stop.is_cancelled());
    stop.cancel();
}

/// A porta só abre com um navegador conectado e fecha ao desligar a captura.
#[tokio::test]
async fn port_follows_the_setting() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::new(
        Store::open(&dir.path().join("rusc.db")).unwrap(),
        http::build_client().unwrap(),
        Engine::default_settings(),
    )
    .unwrap();
    let stop = CancellationToken::new();
    tokio::spawn(local::run(engine.clone(), stop.clone()));
    let hello = json!({ "key_id": &mac(&KEY, &["id"])[..16], "nonce": "abc" });
    // Outro programa pode estar numa das portas: procura a nossa.
    let ours = async || {
        for port in local::PORTS {
            // O Windows insiste por uns 2 s numa porta fechada.
            let probe = tokio::time::timeout(PROBE, try_post(port, "/hello", &hello)).await;
            if matches!(probe, Ok(Ok((200, _)))) {
                return true;
            }
        }
        false
    };
    let becomes = async |want: bool| {
        for _ in 0..100 {
            if ours().await == want {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        false
    };
    assert!(!ours().await);
    engine.pair(&Pairing::new(&hex(&KEY), "").unwrap()).unwrap();
    assert!(becomes(true).await);
    engine
        .set_settings(rusc_ipc::SettingsPatch {
            browser_capture: Some(false),
            ..Default::default()
        })
        .unwrap();
    assert!(becomes(false).await);
    stop.cancel();
}
