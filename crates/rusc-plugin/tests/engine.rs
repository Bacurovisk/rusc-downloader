//! Plugins de ponta a ponta: núcleo, `rusc-plugin` de verdade e um servidor local.

use rusc_core::plugins::Network;
use rusc_core::{Engine, Store};
use rusc_ipc::{AddDownload, DownloadId, DownloadInfo, DownloadStatus, Event, PluginInfo, Rule};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// Pedidos que o servidor recebeu, inteiros.
type Seen = Arc<Mutex<Vec<String>>>;

/// Responde a tudo com um corpo que diz o caminho pedido; `/vai` redireciona
/// para fora dos sites do plugin.
async fn serve() -> (u16, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Seen::default();
    let log = seen.clone();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let log = log.clone();
            tokio::spawn(async move {
                let mut req = Vec::new();
                let mut b = [0u8; 4096];
                while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                    match sock.read(&mut b).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => req.extend_from_slice(&b[..n]),
                    }
                }
                let req = String::from_utf8_lossy(&req).into_owned();
                let path = req.split_whitespace().nth(1).unwrap_or("/").to_owned();
                log.lock().unwrap().push(req);
                let extra = if path == "/vai" {
                    "Location: http://outro.test/\r\n"
                } else {
                    ""
                };
                let status = if path == "/vai" {
                    "302 Found"
                } else {
                    "200 OK"
                };
                let reply = format!(
                    "HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{path}",
                    path.len()
                );
                let _ = sock.write_all(reply.as_bytes()).await;
            });
        }
    });
    (port, seen)
}

struct Lab {
    dir: tempfile::TempDir,
    engine: Engine,
    port: u16,
    seen: Seen,
}

impl Lab {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (port, seen) = serve().await;
        let mut settings = Engine::default_settings();
        settings.download_dir = dir.path().join("d").to_string_lossy().into_owned();
        settings.update_check = false;
        let store = Store::open(&dir.path().join("rusc.db")).unwrap();
        // "site.test" é o servidor local também para os downloads.
        let client = reqwest::Client::builder()
            .no_proxy()
            .resolve("site.test", ([127, 0, 0, 1], port).into())
            .build()
            .unwrap();
        let engine = Engine::new(store, client, settings).unwrap();
        let runner = PathBuf::from(env!("CARGO_BIN_EXE_rusc-plugin"));
        engine
            .set_plugins(dir.path().join("plugins"), runner, Network::ThisPc)
            .unwrap();
        engine.start().unwrap();
        Self {
            dir,
            engine,
            port,
            seen,
        }
    }

    fn zip(&self, hooks: &str, code: &str) -> PathBuf {
        let manifest = format!(
            r#"{{"id":"teste","name":"Teste","version":"1.0","sites":["site.test"],"hooks":[{hooks}],
                "settings":[{{"key":"k","label":"Chave"}}]}}"#
        );
        let path = self.dir.path().join("p.zip");
        write_zip(
            &path,
            &[("teste/plugin.json", &manifest), ("teste/main.lua", code)],
        );
        path
    }

    fn install(&self, hooks: &str, code: &str) -> PluginInfo {
        let plugins = self.engine.plugins().unwrap();
        let zip = self.zip(hooks, code);
        let hash = plugins.inspect(&zip).unwrap().hash;
        plugins.install(&zip, &hash).unwrap().remove(0)
    }

    fn plugin(&self) -> PluginInfo {
        self.engine.plugins().unwrap().list().remove(0)
    }

    fn add(&self, path: &str) -> DownloadId {
        self.request(AddDownload {
            url: format!("http://site.test:{}{path}", self.port),
            ..AddDownload::default()
        })
    }

    fn request(&self, req: AddDownload) -> DownloadId {
        self.engine.add(req).unwrap().id
    }

    async fn finished(&self, id: DownloadId) -> DownloadInfo {
        self.wait(|| {
            let d = self.engine.get(id).unwrap();
            matches!(d.status, DownloadStatus::Completed | DownloadStatus::Failed).then_some(d)
        })
        .await
    }

    async fn wait<T>(&self, check: impl Fn() -> Option<T>) -> T {
        for _ in 0..400 {
            if let Some(v) = check() {
                return v;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("demorou demais: {:?}", self.engine.list());
    }

    fn requests(&self) -> Vec<String> {
        self.seen.lock().unwrap().clone()
    }
}

fn write_zip(path: &Path, files: &[(&str, &str)]) {
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for (name, text) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

/// Busca uma página no site e troca o link por outro, em outro endereço.
fn swap_code(port: u16) -> String {
    format!(
        r#"return {{ on_add = function(d)
            local page = rusc.get((d.url:gsub("/pagina", "/api")), {{ ["X-Chave"] = rusc.settings.k or "-" }})
            return {{ url = "http://127.0.0.1:{port}/arquivo" .. page.body, file_name = "novo:nome.zip" }}
        end }}"#
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn swaps_the_link_and_keeps_the_rules() {
    let lab = Lab::new().await;
    lab.engine
        .set_rules(vec![Rule {
            enabled: true,
            kind: rusc_ipc::FileKind::Archive,
            extensions: Vec::new(),
            site: "site.test".into(),
            folder: "Zips".into(),
            queue_id: None,
        }])
        .unwrap();
    let p = lab.install(r#""on_add""#, &swap_code(lab.port));
    assert!(p.enabled && !p.changed && p.on_add && !p.on_finish);
    let plugins = lab.engine.plugins().unwrap();
    let values = BTreeMap::from([("k".into(), " abc ".into()), ("x".into(), "y".into())]);
    let p = plugins.set_values("teste", values).unwrap().remove(0);
    assert_eq!(p.fields[0].value, "abc");

    let id = lab.request(AddDownload {
        url: format!("http://site.test:{}/pagina", lab.port),
        cookies: Some("s=1".into()),
        ..AddDownload::default()
    });
    let d = lab.finished(id).await;
    assert_eq!(d.status, DownloadStatus::Completed, "{d:?}");
    assert_eq!(d.file_name, "novo_nome.zip");
    assert_eq!(d.url, format!("http://127.0.0.1:{}/arquivo/api", lab.port));
    assert!(d.dir.ends_with("Zips"), "{}", d.dir);
    let text = std::fs::read_to_string(Path::new(&d.dir).join(&d.file_name)).unwrap();
    assert_eq!(text, "/arquivo/api");
    let seen = lab.requests();
    assert!(seen[0].contains("x-chave: abc"), "{}", seen[0]);
    // O cookie era do site da página: nem o plugin nem o outro endereço o recebem.
    assert!(!seen.iter().any(|r| r.contains("s=1")), "{seen:?}");
    assert_eq!(lab.plugin().error, None);

    // Um segundo igual não pisa no primeiro.
    let d = lab.finished(lab.add("/pagina")).await;
    assert_eq!(d.file_name, "novo_nome (1).zip");
    // Com nome conhecido (navegador) o link já é o do arquivo.
    assert!(!plugins.wants(&"http://outro.test/pagina".parse().unwrap()));
}

#[tokio::test(flavor = "multi_thread")]
async fn failures_do_not_stop_the_download() {
    let lab = Lab::new().await;
    for (code, error) in [
        ("error('falhei', 0)", "falhei"),
        (
            "rusc.get('http://outro.test/')",
            "outro.test não está nos sites do plugin",
        ),
        ("rusc.get('http://127.0.0.1/')", "127.0.0.1 não está"),
        (
            "rusc.get((d.url:gsub('/x', '/vai')))",
            "outro.test não está",
        ),
        ("rusc.get(d.url, { Host = 'a' })", "cabeçalho Host"),
        ("return { url = 'file:///c:/x' }", "não é http"),
        ("return 5", "não é um link"),
        ("return {} .. 1", "main.lua:1:"),
        ("while true do rusc.get(d.url) end", "20 páginas"),
        ("while true do end", "demorou demais"),
    ] {
        lab.install(
            r#""on_add""#,
            &format!("return {{ on_add = function(d) {code} end }}"),
        );
        assert_eq!(lab.plugin().error, None, "instalar esquece o erro antigo");
        let d = lab.finished(lab.add("/x")).await;
        assert_eq!(d.status, DownloadStatus::Completed, "{code}: {d:?}");
        assert!(d.url.contains("site.test") || d.url.ends_with("/x"));
        let got = lab.plugin().error.unwrap_or_default();
        assert!(got.contains(error), "{code}: {got}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn tells_about_finished_downloads() {
    let lab = Lab::new().await;
    let port = lab.port;
    let code = format!(
        r#"return {{ on_finish = function(d)
            rusc.post("http://api.site.test:{port}/aviso", rusc.json_encode(d), {{ ["Content-Type"] = "application/json" }})
        end }}"#
    );
    lab.install(r#""on_finish""#, &code);
    let id = lab.request(AddDownload {
        url: format!("http://127.0.0.1:{port}/secreto/a.bin?token=1"),
        ..AddDownload::default()
    });
    lab.finished(id).await;
    let post = lab
        .wait(|| lab.requests().into_iter().find(|r| r.starts_with("POST")))
        .await;
    assert!(post.starts_with("POST /aviso "));
    // Só nome, tamanho e site; o link, não.
    assert!(!post.contains("token"), "{post}");
}

#[tokio::test(flavor = "multi_thread")]
async fn runs_only_what_was_approved() {
    let lab = Lab::new().await;
    let plugins = lab.engine.plugins().unwrap();
    let mut events = lab.engine.subscribe();
    let swap = swap_code(lab.port);

    // O arquivo trocado entre a conferência e a instalação é recusado.
    let hash = plugins
        .inspect(&lab.zip(r#""on_add""#, &swap))
        .unwrap()
        .hash;
    let other = lab.zip(r#""on_add""#, "return {}");
    assert!(plugins.install(&other, &hash).is_err());
    assert!(plugins.list().is_empty());

    let first = lab.install(r#""on_add""#, &swap);
    assert!(matches!(
        events.recv().await,
        Ok(Event::PluginsChanged { .. })
    ));
    let url = format!("http://site.test:{}/pagina", lab.port)
        .parse()
        .unwrap();
    assert!(plugins.wants(&url));
    let zip = lab.zip(r#""on_add""#, &swap);
    assert_eq!(
        plugins.inspect(&zip).unwrap().installed.as_deref(),
        Some("1.0")
    );

    // Código mudado por fora: para de rodar até nova aprovação.
    let main = lab.dir.path().join("plugins/teste/main.lua");
    std::fs::write(&main, format!("{swap} ")).unwrap();
    let p = lab.plugin();
    assert!(!p.enabled && p.changed);
    assert!(!plugins.wants(&url));
    assert!(plugins.set_enabled("teste", true, &first.hash).is_err());
    let p = plugins
        .set_enabled("teste", true, &p.hash)
        .unwrap()
        .remove(0);
    assert!(p.enabled && plugins.wants(&url));
    let p = plugins.set_enabled("teste", false, "").unwrap().remove(0);
    assert!(!p.enabled && !p.changed && !plugins.wants(&url));

    // Pasta colocada à mão aparece, mas desligada e à espera de aprovação.
    let manual = lab.dir.path().join("plugins/manual");
    std::fs::create_dir_all(&manual).unwrap();
    std::fs::write(manual.join("main.lua"), "return {}").unwrap();
    std::fs::write(
        manual.join("plugin.json"),
        r#"{"id":"manual","name":"A manual","version":"1","hooks":["on_finish"]}"#,
    )
    .unwrap();
    let list = plugins.list();
    assert!(list[0].id == "manual" && !list[0].enabled && list[0].changed);

    for bad in ["../d", "nada", ""] {
        assert!(plugins.remove(bad).is_err(), "{bad}");
    }
    assert_eq!(plugins.remove("teste").unwrap().len(), 1);
    assert!(!main.exists());
}

#[test]
fn official_plugins_are_valid() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let lab = rt.block_on(Lab::new());
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
    for id in ["github-latest", "telegram"] {
        let read = |n: &str| std::fs::read_to_string(source.join(id).join(n)).unwrap();
        let plugins = lab.engine.plugins().unwrap();
        let folder = plugins
            .inspect(&source.join(id).join("plugin.json"))
            .unwrap();
        let zip = lab.dir.path().join("oficial.zip");
        let files = [
            ("plugin.json", read("plugin.json")),
            ("main.lua", read("main.lua")),
        ];
        write_zip(&zip, &files.each_ref().map(|(n, t)| (*n, t.as_str())));
        let info = plugins.inspect(&zip).unwrap();
        assert_eq!(info.hash, folder.hash);
        assert_eq!(info.id, id);
        assert_eq!(info.installed, None);
    }
}
