//! Atualização do próprio Rusc, com um GitHub de mentira. A chave e as
//! assinaturas foram criadas só para estes testes, com os mesmos comandos de
//! `installer\new-key.ps1` e `installer\sign.ps1`.

use rusc_core::update::{CURRENT, Updater};
use rusc_core::{Engine, Store, http};
use rusc_ipc::{AppUpdate, UpdateCheck};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const KEY: &str = "untrusted comment: minisign public key: BFE1AD81446C494F\n\
RWRPSWxEga3hv08ik5P787PyooZleipO6Lj7ZcoMJwF4yz9hKgr6kW8j";
/// Conteúdo assinado. Não é um programa, então abri-lo sempre falha.
const SETUP: &[u8] = b"instalador de teste\n";
/// Assinatura de `SETUP` com o nome `rusc-downloader-9.9.9-setup-x64.exe`.
const SIGNATURE: &str = "untrusted comment: signature from tauri secret key\n\
RURPSWxEga3hv/ZMrGSVTqwl6MqZSO0gRtkPVurVFs+WIjpZNLKr+f5ivYshSnnXkGtqNtC4AoOtcKwAnmWBmT59cEiP48YpgQo=\n\
trusted comment: timestamp:1797905657\tfile:rusc-downloader-9.9.9-setup-x64.exe\n\
z2PhyiGEIhlEB98iG/si5FKzXf9OJ+7z/zi3Xt3p+BLJjKnHB/JXzXrzWx1JjzbCxt63Uw05hBaY1gp6UizpDw==";

/// Responde como o GitHub: "latest" redireciona para a versão, e ela tem o
/// instalador e a assinatura. Devolve o endereço e os pedidos recebidos.
async fn fake_github(
    latest: &'static str,
    setup: &'static [u8],
    signature: &'static str,
) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/repo", listener.local_addr().unwrap());
    let requests = Arc::new(Mutex::new(Vec::new()));
    let (location, seen) = (base.clone(), requests.clone());
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let mut req = [0u8; 4096];
            let n = sock.read(&mut req).await.unwrap_or(0);
            let req = String::from_utf8_lossy(&req[..n]);
            let path = req.split(' ').nth(1).unwrap_or("").to_owned();
            let (head, body): (String, &[u8]) = if path.contains("/latest/") {
                let to = format!("{location}/releases/download/v{latest}/SHA256SUMS");
                (format!("302 Found\r\nLocation: {to}"), b"")
            } else if path.ends_with(".minisig") {
                ("200 OK".into(), signature.as_bytes())
            } else {
                ("200 OK".into(), setup)
            };
            seen.lock().unwrap().push(path);
            let head = format!(
                "HTTP/1.1 {head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = sock.write_all(head.as_bytes()).await;
            let _ = sock.write_all(body).await;
        }
    });
    (base, requests)
}

struct Setup {
    engine: Engine,
    requests: Arc<Mutex<Vec<String>>>,
    tmp: tempfile::TempDir,
}

impl Setup {
    async fn new(
        latest: &'static str,
        setup: &'static [u8],
        signature: &'static str,
        installed: bool,
    ) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let (repo, requests) = fake_github(latest, setup, signature).await;
        let store = Store::open(&tmp.path().join("rusc.db")).unwrap();
        let client = http::build_client().unwrap();
        let engine = Engine::new(store, client, Engine::default_settings()).unwrap();
        let dir = tmp.path().join("update");
        engine.set_updater(Updater::custom(repo, KEY, dir, installed));
        engine.start().unwrap();
        Self {
            engine,
            requests,
            tmp,
        }
    }

    /// Procura, manda instalar e espera o resultado.
    async fn install(&self) -> AppUpdate {
        assert!(self.engine.check_app_update().await);
        self.engine.install_app_update().unwrap();
        for _ in 0..200 {
            let info = self.engine.app_update();
            if info.installing.is_none() {
                return info;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("tempo esgotado: {:?}", self.engine.app_update());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn check_only_tells() {
    let s = Setup::new("9.9.9", SETUP, SIGNATURE, true).await;
    let before = s.engine.app_update();
    assert_eq!((before.current.as_str(), before.latest), (CURRENT, None));
    assert!(s.engine.check_app_update().await);
    let info = s.engine.app_update();
    assert_eq!(info.latest.as_deref(), Some("9.9.9"));
    assert_eq!(info.check, UpdateCheck::Done);
    assert!(info.can_install);
    let requests = s.requests.lock().unwrap().clone();
    assert_eq!(requests, ["/repo/releases/latest/download/SHA256SUMS"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn same_version_is_not_an_update() {
    let s = Setup::new(CURRENT, SETUP, SIGNATURE, true).await;
    assert!(s.engine.check_app_update().await);
    assert_eq!(s.engine.app_update().latest, None);
    assert!(s.engine.install_app_update().is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_strange_versions() {
    let s = Setup::new("9.9.9-..%5Cx", SETUP, SIGNATURE, true).await;
    assert!(!s.engine.check_app_update().await);
    assert_eq!(s.engine.app_update().check, UpdateCheck::Failed);
}

#[tokio::test(flavor = "multi_thread")]
async fn portable_copy_only_tells() {
    let s = Setup::new("9.9.9", SETUP, SIGNATURE, false).await;
    assert!(s.engine.check_app_update().await);
    assert!(!s.engine.app_update().can_install);
    assert!(s.engine.install_app_update().is_err());
    assert_eq!(s.requests.lock().unwrap().len(), 1, "não baixou nada");
}

/// Com a assinatura certa chega a abrir o arquivo (e falha, por não ser um programa).
#[tokio::test(flavor = "multi_thread")]
async fn opens_only_after_checking_the_signature() {
    let s = Setup::new("9.9.9", SETUP, SIGNATURE, true).await;
    let error = s.install().await.error.unwrap();
    assert!(error.starts_with("não foi possível abrir"), "{error}");
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_a_tampered_installer() {
    let s = Setup::new("9.9.9", b"outro instalador..\n", SIGNATURE, true).await;
    let error = s.install().await.error.unwrap();
    assert!(error.contains("assinatura"), "{error}");
    assert!(!s.tmp.path().join("update").exists(), "apagou o arquivo");
}

/// Instalador antigo, de assinatura válida, publicado como se fosse mais novo.
#[tokio::test(flavor = "multi_thread")]
async fn refuses_an_old_installer_as_new() {
    let s = Setup::new("9.9.10", SETUP, SIGNATURE, true).await;
    let error = s.install().await.error.unwrap();
    assert!(error.contains("assinatura"), "{error}");
    let requests = s.requests.lock().unwrap().clone();
    assert!(
        requests.iter().all(|r| !r.ends_with(".exe")),
        "{requests:?}"
    );
}

/// A mesma assinatura com o nome trocado: o nome também é assinado.
#[tokio::test(flavor = "multi_thread")]
async fn refuses_a_renamed_signature() {
    let forged = SIGNATURE.replace("9.9.9", "9.9.10").leak();
    let s = Setup::new("9.9.10", SETUP, forged, true).await;
    let error = s.install().await.error.unwrap();
    assert!(error.contains("assinatura"), "{error}");
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_another_key() {
    // Mesmo formato, mas assinado por outra chave.
    const OTHER: &str = "untrusted comment: signature from tauri secret key\n\
RURgIcTIACl7BRiUJ4fxDPu49f+xPDG3QP+Fhv5BYUG3TNGSRARAc3G5SM7eM2vC9VdC57U2XqevGWWxt6daB5neQ20DtN/5kAk=\n\
trusted comment: timestamp:1797905834\tfile:rusc-downloader-9.9.9-setup-x64.exe\n\
dvLT/45fSkHD8qPy2iqfvOJoLXKO6/N1TWyVqzliaTkKzoS70/dNxYOi9u5G11rvTzcoEHSZ1zNDu9hueExqAg==";
    let s = Setup::new("9.9.9", SETUP, OTHER, true).await;
    let error = s.install().await.error.unwrap();
    assert!(error.contains("assinatura"), "{error}");
}
