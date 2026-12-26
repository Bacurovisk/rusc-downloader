//! Plugins em Lua (experimental).
//!
//! Cada um é uma pasta com `plugin.json` (quem é e o que pode) e `main.lua`.
//! Só roda o conteúdo exato que o usuário aprovou: o SHA-256 dos dois arquivos
//! é conferido a cada chamada, e qualquer mudança desliga o plugin até ele
//! aprovar de novo.
//!
//! O código nunca roda neste processo. Cada chamada inicia um `rusc-plugin`,
//! que não tem acesso a arquivos nem à rede; as páginas são pedidas a este
//! módulo, que só busca nos sites declarados e nunca em endereços da rede
//! local. Se o plugin falha ou demora, o download segue sem ele.

use anyhow::{Context, Result, anyhow, bail};
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, LOCATION};
use reqwest::{Client, Method, Url, redirect};
use rusc_i18n::{t, tr};
use rusc_ipc::plugin::{Call, Fetch, FetchReply, Hook, Message};
use rusc_ipc::{Event, PluginField, PluginInfo};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{self, Read, Seek};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{Semaphore, broadcast};
use tracing::{info, warn};

use crate::store::{DownloadRow, Store};
use crate::{http, proc, rules};

const MANIFEST: &str = "plugin.json";
const CODE: &str = "main.lua";
const MAX_MANIFEST: u64 = 16 * 1024;
const MAX_CODE: u64 = 256 * 1024;
const MAX_SITES: usize = 10;
const MAX_FIELDS: usize = 5;
const MAX_VALUE: usize = 1000;

/// Tempo de uma chamada inteira, com a rede.
const CALL_TIMEOUT: Duration = Duration::from_secs(30);
/// Chamadas ao mesmo tempo, somando todos os plugins.
const MAX_CALLS: usize = 4;
/// Páginas e linhas de log por chamada.
const MAX_FETCHES: u32 = 20;
const MAX_LOGS: u32 = 50;
const MAX_REDIRECTS: u32 = 5;
const MAX_BODY: usize = 2 * 1024 * 1024;
/// Uma mensagem do `rusc-plugin`. Ele tem 32 MB de memória; passar disto é abuso.
const MAX_LINE: u64 = 4 * 1024 * 1024;

/// O `rusc-plugin` que vem com o Rusc, na mesma pasta do núcleo.
pub fn runner() -> Result<PathBuf> {
    let exe =
        std::env::current_exe().with_context(|| t!("não foi possível achar a pasta do Rusc"))?;
    Ok(exe.with_file_name(if cfg!(windows) {
        "rusc-plugin.exe"
    } else {
        "rusc-plugin"
    }))
}

/// `plugin.json`.
#[derive(Debug, Deserialize)]
struct Manifest {
    id: String,
    name: String,
    version: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    sites: Vec<String>,
    hooks: Vec<Hook>,
    #[serde(default)]
    settings: Vec<PluginField>,
}

/// Os dois arquivos de um plugin, já conferidos.
struct Package {
    manifest: Manifest,
    raw_manifest: Vec<u8>,
    code: String,
    hash: String,
}

/// O que fica salvo sobre cada plugin.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    enabled: bool,
    /// Conteúdo que o usuário aprovou.
    #[serde(default)]
    approved: String,
    #[serde(default)]
    values: BTreeMap<String, String>,
}

/// Link que um plugin deu no lugar do original.
#[derive(Debug)]
pub struct Found {
    /// Nome do plugin.
    pub plugin: String,
    pub url: Url,
    pub file_name: Option<String>,
}

pub struct Plugins {
    dir: PathBuf,
    runner: PathBuf,
    store: Arc<Store>,
    events: broadcast::Sender<Event>,
    client: Client,
    calls: Semaphore,
    saved: Mutex<BTreeMap<String, Saved>>,
    /// Último erro de cada plugin.
    errors: Mutex<HashMap<String, String>>,
    network: Network,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Plugins {
    pub fn new(
        dir: PathBuf,
        runner: PathBuf,
        store: Arc<Store>,
        events: broadcast::Sender<Event>,
        network: Network,
    ) -> Result<Self> {
        let saved = match store.plugins()? {
            // Ilegível: todos ficam desligados e o usuário aprova de novo.
            Some(json) => serde_json::from_str(&json).unwrap_or_default(),
            None => BTreeMap::new(),
        };
        Ok(Self {
            dir,
            runner,
            store,
            events,
            client: build_client(network)?,
            calls: Semaphore::new(MAX_CALLS),
            saved: Mutex::new(saved),
            errors: Mutex::new(HashMap::new()),
            network,
        })
    }

    pub fn list(&self) -> Vec<PluginInfo> {
        let mut list: Vec<PluginInfo> = self.ids().iter().map(|id| self.info(id)).collect();
        list.sort_by_key(|p| p.name.to_lowercase());
        list
    }

    /// Lê um `.zip` (ou o `plugin.json` de uma pasta) para o usuário conferir. Nada é instalado.
    pub fn inspect(&self, path: &Path) -> Result<PluginInfo> {
        let package = Package::from_path(path)?;
        let id = package.manifest.id.clone();
        let mut info = package.info();
        info.installed = self.load(&id).ok().map(|p| p.manifest.version);
        Ok(info)
    }

    /// Instala (ou troca pela outra versão) e liga. `hash` é o do conteúdo que
    /// o usuário conferiu.
    pub fn install(&self, path: &Path, hash: &str) -> Result<Vec<PluginInfo>> {
        let package = Package::from_path(path)?;
        if package.hash != hash {
            bail!(t!(
                "o arquivo mudou depois da conferência; escolha-o de novo"
            ));
        }
        let id = package.manifest.id.clone();
        let dir = self.dir.join(&id);
        fs::create_dir_all(&dir)
            .and_then(|()| fs::write(dir.join(CODE), &package.code))
            .and_then(|()| fs::write(dir.join(MANIFEST), &package.raw_manifest))
            .with_context(|| t!("não foi possível gravar o plugin"))?;
        info!("plugin \"{id}\" {} instalado", package.manifest.version);
        self.update(&id, |s| {
            s.enabled = true;
            s.approved = package.hash;
        })
    }

    pub fn set_enabled(&self, id: &str, enabled: bool, hash: &str) -> Result<Vec<PluginInfo>> {
        if enabled && self.load(id)?.hash != hash {
            bail!(t!("o plugin mudou depois da conferência; confira de novo"));
        }
        self.update(id, |s| {
            s.enabled = enabled;
            if enabled {
                s.approved = hash.to_owned();
            }
        })
    }

    pub fn set_values(
        &self,
        id: &str,
        values: BTreeMap<String, String>,
    ) -> Result<Vec<PluginInfo>> {
        let fields = self.load(id)?.manifest.settings;
        let mut clean = BTreeMap::new();
        for (key, value) in values {
            let value = value.trim();
            if value.chars().count() > MAX_VALUE {
                bail!(t!(
                    "texto longo demais (máximo de {max} caracteres)",
                    max = MAX_VALUE
                ));
            }
            if !value.is_empty() && fields.iter().any(|f| f.key == key) {
                clean.insert(key, value.to_owned());
            }
        }
        self.update(id, |s| s.values = clean)
    }

    pub fn remove(&self, id: &str) -> Result<Vec<PluginInfo>> {
        if !self.ids().iter().any(|i| i == id) {
            bail!(t!("plugin \"{id}\" não encontrado", id));
        }
        fs::remove_dir_all(self.dir.join(id))
            .with_context(|| t!("não foi possível apagar o plugin"))?;
        info!("plugin \"{id}\" removido");
        let mut saved = lock(&self.saved).clone();
        saved.remove(id);
        self.save(id, saved)
    }

    /// Algum plugin ligado trata links deste site?
    pub fn wants(&self, url: &Url) -> bool {
        !self.for_link(url).is_empty()
    }

    /// Passa um link pelos plugins; vale o primeiro que der outro.
    pub async fn on_add(&self, url: &str) -> Option<Found> {
        let url = Url::parse(url).ok()?;
        for (package, values) in self.for_link(&url) {
            let arg = serde_json::json!({ "url": url.as_str() });
            let result = match self.call(&package, values, Hook::OnAdd, arg).await {
                Ok(value) => self.check_link(&url, value).await,
                Err(e) => Err(e),
            };
            self.note(&package.manifest, result.as_ref().err());
            if let Ok(Some((url, file_name))) = result {
                return Some(Found {
                    plugin: package.manifest.name,
                    url,
                    file_name,
                });
            }
        }
        None
    }

    /// Avisa os plugins de um download concluído.
    pub async fn on_finish(&self, row: &DownloadRow) {
        let site = Url::parse(&row.url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned));
        let arg = serde_json::json!({
            "name": row.file_name,
            "size": row.total_size.unwrap_or(row.downloaded),
            "site": site,
        });
        for (package, values) in self.active(Hook::OnFinish) {
            let result = self
                .call(&package, values, Hook::OnFinish, arg.clone())
                .await;
            self.note(&package.manifest, result.err().as_ref());
        }
    }

    /// Pastas com nome de plugin.
    fn ids(&self) -> Vec<String> {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|id| check_id(id).is_ok())
            .collect()
    }

    fn info(&self, id: &str) -> PluginInfo {
        let saved = lock(&self.saved).get(id).cloned().unwrap_or_default();
        let mut info = match self.load(id) {
            Ok(package) => package.info(),
            Err(e) => {
                return PluginInfo {
                    id: id.to_owned(),
                    name: id.to_owned(),
                    error: Some(format!("{e:#}")),
                    ..PluginInfo::default()
                };
            }
        };
        let approved = saved.approved == info.hash;
        info.enabled = saved.enabled && approved;
        info.changed = !approved;
        // O erro era do código anterior.
        info.error = lock(&self.errors).get(id).filter(|_| approved).cloned();
        for field in &mut info.fields {
            field.value = saved.values.get(&field.key).cloned().unwrap_or_default();
        }
        info
    }

    fn load(&self, id: &str) -> Result<Package> {
        check_id(id)?;
        let package = Package::from_dir(&self.dir.join(id))?;
        if package.manifest.id != id {
            bail!(t!(
                "a pasta deveria se chamar \"{id}\"",
                id = package.manifest.id
            ));
        }
        Ok(package)
    }

    /// Plugins ligados, sem mudanças desde a aprovação, com esta função.
    fn active(&self, hook: Hook) -> Vec<(Package, BTreeMap<String, String>)> {
        let saved = lock(&self.saved).clone();
        saved
            .into_iter()
            .filter(|(_, s)| s.enabled)
            .filter_map(|(id, s)| {
                let package = self.load(&id).ok()?;
                (package.hash == s.approved && package.manifest.hooks.contains(&hook))
                    .then_some((package, s.values))
            })
            .collect()
    }

    fn for_link(&self, url: &Url) -> Vec<(Package, BTreeMap<String, String>)> {
        let mut list = self.active(Hook::OnAdd);
        list.retain(|(p, _)| p.manifest.covers(url));
        list
    }

    fn update(&self, id: &str, change: impl FnOnce(&mut Saved)) -> Result<Vec<PluginInfo>> {
        let mut saved = lock(&self.saved).clone();
        change(saved.entry(id.to_owned()).or_default());
        self.save(id, saved)
    }

    fn save(&self, id: &str, saved: BTreeMap<String, Saved>) -> Result<Vec<PluginInfo>> {
        self.store.set_plugins(&serde_json::to_string(&saved)?)?;
        *lock(&self.saved) = saved;
        // O erro era da situação anterior.
        lock(&self.errors).remove(id);
        Ok(self.emit())
    }

    fn emit(&self) -> Vec<PluginInfo> {
        let plugins = self.list();
        let _ = self.events.send(Event::PluginsChanged {
            plugins: plugins.clone(),
        });
        plugins
    }

    /// Guarda (ou esquece) o erro do plugin e avisa a janela se mudou.
    fn note(&self, manifest: &Manifest, error: Option<&anyhow::Error>) {
        let error = error.map(|e| format!("{e:#}"));
        if let Some(e) = &error {
            warn!("plugin \"{}\": {e}", manifest.id);
        }
        let changed = {
            let mut errors = lock(&self.errors);
            let old = match &error {
                Some(e) => errors.insert(manifest.id.clone(), e.clone()),
                None => errors.remove(&manifest.id),
            };
            old != error
        };
        if changed {
            self.emit();
        }
    }

    async fn call(
        &self,
        package: &Package,
        settings: BTreeMap<String, String>,
        hook: Hook,
        arg: serde_json::Value,
    ) -> Result<serde_json::Value> {
        let _turn = self.calls.acquire().await?;
        let call = Call {
            code: package.code.clone(),
            hook,
            arg,
            settings,
        };
        let talk = self.talk(&package.manifest, &call);
        tokio::time::timeout(CALL_TIMEOUT, talk)
            .await
            .map_err(|_| anyhow!(t!("o plugin demorou demais")))?
    }

    /// Conversa com o `rusc-plugin` até o resultado. Ao sair daqui, por
    /// qualquer motivo, o processo é encerrado.
    async fn talk(&self, manifest: &Manifest, call: &Call) -> Result<serde_json::Value> {
        let mut cmd = proc::command(&self.runner);
        cmd.stdin(Stdio::piped()).stderr(Stdio::null());
        let (mut child, _tree) =
            proc::spawn(&mut cmd).with_context(|| t!("não foi possível iniciar o rusc-plugin"))?;
        let mut stdin = child.stdin.take().with_context(|| t!("sem stdin"))?;
        let mut stdout = BufReader::new(child.stdout.take().with_context(|| t!("sem stdout"))?);
        send(&mut stdin, call).await?;
        let (mut fetches, mut logs) = (0, 0);
        loop {
            let mut line = String::new();
            (&mut stdout).take(MAX_LINE).read_line(&mut line).await?;
            if !line.ends_with('\n') {
                bail!(t!("o plugin parou sem responder"));
            }
            match serde_json::from_str(&line)? {
                Message::Done { value } => return Ok(value),
                Message::Failed { message } => bail!(tr(&message)),
                Message::Log { text } => {
                    logs += 1;
                    if logs <= MAX_LOGS {
                        let text: String = text.chars().take(500).collect();
                        info!("plugin \"{}\": {text:?}", manifest.id);
                    }
                }
                Message::Fetch(fetch) => {
                    fetches += 1;
                    let page = if fetches > MAX_FETCHES {
                        Err(anyhow!(t!(
                            "o limite é de {max} páginas por vez",
                            max = MAX_FETCHES
                        )))
                    } else {
                        self.fetch(manifest, fetch).await
                    };
                    let reply = page.unwrap_or_else(|e| FetchReply::Error {
                        message: format!("{e:#}"),
                    });
                    send(&mut stdin, &reply).await?;
                }
            }
        }
    }

    /// Busca uma página para o plugin, só nos sites dele.
    async fn fetch(&self, manifest: &Manifest, fetch: Fetch) -> Result<FetchReply> {
        let mut url = Url::parse(&fetch.url).with_context(|| t!("endereço inválido"))?;
        let mut headers = plugin_headers(&fetch.headers)?;
        let method = if fetch.body.is_some() {
            Method::POST
        } else {
            Method::GET
        };
        for _ in 0..=MAX_REDIRECTS {
            if !manifest.covers(&url) {
                bail!(t!(
                    "{site} não está nos sites do plugin",
                    site = url
                        .host_str()
                        .map_or_else(|| t!("este endereço"), str::to_owned)
                ));
            }
            let mut req = self
                .client
                .request(method.clone(), url.clone())
                .headers(headers.clone());
            if let Some(body) = &fetch.body {
                req = req.body(body.clone());
            }
            // Sem o endereço no erro: ele pode levar uma chave do usuário.
            let sent = req.send().await.map_err(reqwest::Error::without_url);
            let mut resp = sent.with_context(|| {
                t!(
                    "sem resposta de {site}",
                    site = url.host_str().unwrap_or_default()
                )
            })?;
            let next = resp
                .headers()
                .get(LOCATION)
                .filter(|_| resp.status().is_redirection() && method == Method::GET)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| url.join(v).ok());
            if let Some(next) = next {
                if next.origin() != url.origin() {
                    headers.remove(reqwest::header::AUTHORIZATION);
                    headers.remove(reqwest::header::COOKIE);
                }
                url = next;
                continue;
            }
            let mut body = Vec::new();
            while let Some(chunk) = resp.chunk().await.map_err(reqwest::Error::without_url)? {
                if body.len() + chunk.len() > MAX_BODY {
                    bail!(t!("a página é grande demais"));
                }
                body.extend_from_slice(&chunk);
            }
            return Ok(FetchReply::Ok {
                status: resp.status().as_u16(),
                body: String::from_utf8_lossy(&body).into_owned(),
            });
        }
        bail!(t!("redirecionamentos demais"))
    }

    /// Confere o que `on_add` devolveu: nada, ou `{ url, file_name }`.
    async fn check_link(
        &self,
        original: &Url,
        value: serde_json::Value,
    ) -> Result<Option<(Url, Option<String>)>> {
        #[derive(Deserialize)]
        struct Link {
            url: Option<String>,
            file_name: Option<String>,
        }
        if value.is_null() {
            return Ok(None);
        }
        let link: Link = serde_json::from_value(value)
            .with_context(|| t!("o plugin devolveu algo que não é um link"))?;
        let url = match link.url {
            Some(u) => Url::parse(&u).with_context(|| t!("o plugin devolveu um link inválido"))?,
            None => original.clone(),
        };
        if !matches!(url.scheme(), "http" | "https") {
            bail!(t!("o plugin devolveu um link que não é http nem https"));
        }
        if original.scheme() == "https" && url.scheme() != "https" {
            bail!(t!(
                "o plugin trocou um link seguro (https) por um sem proteção"
            ));
        }
        if self.network == Network::Public && is_local(&url).await {
            bail!(t!("o plugin devolveu um endereço da rede local"));
        }
        let file_name = link
            .file_name
            .filter(|n| !n.trim().is_empty())
            .map(|n| http::sanitize_file_name(&n));
        Ok(Some((url, file_name)))
    }
}

async fn send(to: &mut tokio::process::ChildStdin, message: &impl Serialize) -> Result<()> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    to.write_all(&line)
        .await
        .with_context(|| t!("o plugin parou sem responder"))
}

fn build_client(network: Network) -> Result<Client> {
    Client::builder()
        .user_agent(http::USER_AGENT)
        .http1_only()
        .timeout(Duration::from_secs(20))
        // Seguidos à mão, para conferir o site de cada um.
        .redirect(redirect::Policy::none())
        .dns_resolver(network)
        .build()
        .with_context(|| t!("falha ao criar o cliente HTTP"))
}

/// Que endereços os plugins alcançam.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Network {
    /// Só os públicos: um site declarado não pode servir de atalho para o
    /// roteador, por exemplo.
    Public,
    /// Todo nome leva a este PC (testes).
    ThisPc,
}

impl Resolve for Network {
    fn resolve(&self, name: Name) -> Resolving {
        if *self == Self::ThisPc {
            let here = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
            return Box::pin(async move { Ok(Box::new(std::iter::once(here)) as Addrs) });
        }
        Box::pin(async move {
            let found: Vec<SocketAddr> = tokio::net::lookup_host((name.as_str(), 0))
                .await?
                .filter(|a| is_public(a.ip()))
                .collect();
            if found.is_empty() {
                return Err(t!("o endereço é da rede local").into());
            }
            Ok(Box::new(found.into_iter()) as Addrs)
        })
    }
}

/// O link leva ao PC ou à rede local? Um nome que não resolve conta como não:
/// o download falha sozinho.
async fn is_local(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return true;
    };
    let host = host.trim_matches(['[', ']']);
    match tokio::net::lookup_host((host, 0)).await {
        Ok(mut addrs) => addrs.any(|a| !is_public(a.ip())),
        Err(_) => false,
    }
}

fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => {
            let s = ip.segments();
            if let Some(v4) = ip.to_ipv4_mapped() {
                return is_public_v4(v4);
            }
            let embedded = |a: u16, b: u16| {
                let ([a, b], [c, d]) = (a.to_be_bytes(), b.to_be_bytes());
                is_public_v4(Ipv4Addr::new(a, b, c, d))
            };
            match s {
                // NAT64 e 6to4 levam um IPv4 dentro.
                [0x64, 0xff9b, 0, 0, 0, 0, a, b] | [0x2002, a, b, ..] => embedded(a, b),
                [0x2001, 0xdb8, ..] => false,
                // O resto do espaço público atual é 2000::/3.
                _ => s[0] & 0xe000 == 0x2000,
            }
        }
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_documentation()
        || a == 0
        || a >= 224
        || (a == 100 && b & 0xc0 == 64)
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && b & 0xfe == 18))
}

/// Cabeçalhos que o plugin pediu, menos os que são da conexão.
fn plugin_headers(list: &BTreeMap<String, String>) -> Result<HeaderMap> {
    let mut headers = HeaderMap::new();
    for (name, value) in list {
        let lower = name.to_ascii_lowercase();
        let reserved = [
            "host",
            "connection",
            "content-length",
            "transfer-encoding",
            "upgrade",
        ];
        if reserved.contains(&lower.as_str()) || lower.starts_with("proxy-") {
            bail!(t!("o plugin não pode mudar o cabeçalho {name}", name));
        }
        headers.insert(
            HeaderName::try_from(lower).with_context(|| t!("cabeçalho inválido"))?,
            HeaderValue::from_str(value).with_context(|| t!("cabeçalho inválido"))?,
        );
    }
    Ok(headers)
}

fn read_limited(from: impl Read, name: &str, max: u64) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    from.take(max + 1).read_to_end(&mut data)?;
    if data.len() as u64 > max {
        bail!(t!(
            "{name} passa do limite de {max} KB",
            name,
            max = max / 1024
        ));
    }
    Ok(data)
}

/// O identificador vira nome de pasta: só letras minúsculas, números e hífen.
fn check_id(id: &str) -> Result<()> {
    let valid = (1..=40).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && http::sanitize_file_name(id) == id;
    if !valid {
        bail!(t!(
            "identificador de plugin inválido: \"{id}\" (use letras minúsculas, números e hífen)",
            id
        ));
    }
    Ok(())
}

/// Texto do autor para mostrar na janela: uma linha, sem caracteres invisíveis
/// que poderiam embaralhar o que o usuário lê ao aprovar.
fn clean_text(text: &str, max: usize) -> String {
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    let text: String = text
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !hidden(*c))
        .collect();
    text.trim().chars().take(max).collect()
}

impl Manifest {
    fn parse(raw: &[u8]) -> Result<Self> {
        // O Bloco de Notas pode gravar com BOM.
        let raw = raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(raw);
        let mut m: Self =
            serde_json::from_slice(raw).with_context(|| t!("{file} inválido", file = MANIFEST))?;
        check_id(&m.id)?;
        m.name = clean_text(&m.name, 60);
        m.version = clean_text(&m.version, 20);
        m.description = clean_text(&m.description, 200);
        m.author = clean_text(&m.author, 60);
        if m.name.is_empty() || m.version.is_empty() {
            bail!(t!("falta o nome ou a versão no {file}", file = MANIFEST));
        }
        if m.hooks.is_empty() {
            bail!(t!("o plugin não diz quando deve rodar (hooks)"));
        }
        if m.sites.len() > MAX_SITES {
            bail!(t!("o limite é de {max} sites por plugin", max = MAX_SITES));
        }
        for site in &mut m.sites {
            *site = clean_domain(site)?;
        }
        if m.sites.is_empty() && m.hooks.contains(&Hook::OnAdd) {
            bail!(t!("o plugin não diz de que sites são os links (sites)"));
        }
        if m.settings.len() > MAX_FIELDS {
            bail!(t!(
                "o limite é de {max} opções por plugin",
                max = MAX_FIELDS
            ));
        }
        for field in &mut m.settings {
            field.label = clean_text(&field.label, 60);
            field.value = String::new();
            if field.key.is_empty() || field.label.is_empty() {
                bail!(t!("opção sem chave ou sem nome no {file}", file = MANIFEST));
            }
        }
        Ok(m)
    }

    /// O plugin pode ver e acessar este endereço?
    fn covers(&self, url: &Url) -> bool {
        matches!(url.scheme(), "http" | "https")
            && url
                .host_str()
                .is_some_and(|h| self.sites.iter().any(|s| rules::on_site(h, s)))
    }
}

/// Só domínios: nada de IP, `localhost` ou final inteiro (`com`).
fn clean_domain(text: &str) -> Result<String> {
    let site = rules::clean_site(text)?;
    let ends_in_number = site
        .rsplit('.')
        .next()
        .is_some_and(|l| l.bytes().all(|b| b.is_ascii_digit()));
    if !site.contains('.') || site.contains(':') || ends_in_number {
        bail!(t!(
            "site inválido no {file}: \"{text}\" (ex.: exemplo.com)",
            file = MANIFEST,
            text
        ));
    }
    Ok(site)
}

impl Package {
    fn new(raw_manifest: Vec<u8>, code: Vec<u8>) -> Result<Self> {
        let mut hash = Sha256::new();
        hash.update((raw_manifest.len() as u64).to_le_bytes());
        hash.update(&raw_manifest);
        hash.update(&code);
        let hash = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        Ok(Self {
            manifest: Manifest::parse(&raw_manifest)?,
            raw_manifest,
            code: String::from_utf8(code)
                .with_context(|| t!("{file} não está em UTF-8", file = CODE))?,
            hash,
        })
    }

    /// `.zip` ou o `plugin.json` de uma pasta, para quem está escrevendo um.
    fn from_path(path: &Path) -> Result<Self> {
        if path.file_name().is_some_and(|n| n == MANIFEST) {
            return Self::from_dir(path.parent().unwrap_or(Path::new("")));
        }
        Self::from_zip(path)
    }

    fn from_dir(dir: &Path) -> Result<Self> {
        let read = |name: &str, max| {
            let file = File::open(dir.join(name)).with_context(|| t!("falta o {name}", name))?;
            read_limited(file, name, max)
        };
        Self::new(read(MANIFEST, MAX_MANIFEST)?, read(CODE, MAX_CODE)?)
    }

    /// Lê só os dois arquivos, na raiz do `.zip` ou dentro de uma única pasta.
    fn from_zip(path: &Path) -> Result<Self> {
        let file = File::open(path).with_context(|| t!("não foi possível abrir o arquivo"))?;
        let mut zip =
            zip::ZipArchive::new(file).with_context(|| t!("o arquivo não é um .zip válido"))?;
        let manifest = zip
            .file_names()
            .flatten()
            .find(|n| {
                n.strip_suffix(MANIFEST)
                    .is_some_and(|dir| dir.is_empty() || dir.find('/') == Some(dir.len() - 1))
            })
            .with_context(|| {
                t!(
                    "este .zip não é um plugin do Rusc: falta o {file}",
                    file = MANIFEST
                )
            })?
            .into_owned();
        let code = format!("{}{CODE}", manifest.trim_end_matches(MANIFEST));
        Self::new(
            read_entry(&mut zip, &manifest, MAX_MANIFEST)?,
            read_entry(&mut zip, &code, MAX_CODE)?,
        )
    }

    fn info(self) -> PluginInfo {
        let m = self.manifest;
        PluginInfo {
            on_add: m.hooks.contains(&Hook::OnAdd),
            on_finish: m.hooks.contains(&Hook::OnFinish),
            id: m.id,
            name: m.name,
            version: m.version,
            description: m.description,
            author: m.author,
            sites: m.sites,
            fields: m.settings,
            hash: self.hash,
            ..PluginInfo::default()
        }
    }
}

fn read_entry<R: Read + Seek>(
    zip: &mut zip::ZipArchive<R>,
    name: &str,
    max: u64,
) -> Result<Vec<u8>> {
    let entry = zip
        .by_name(name)
        .map_err(io::Error::from)
        .with_context(|| t!("falta o {name} no .zip", name))?;
    read_limited(entry, name, max)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(extra: &str) -> Result<Manifest> {
        Manifest::parse(
            format!(r#"{{"id":"a-1","name":"A","version":"1","hooks":["on_finish"]{extra}}}"#)
                .as_bytes(),
        )
    }

    #[test]
    fn manifest_rules() {
        let m = manifest(r#","sites":["https://www.Exemplo.com/x"],"description":"a\u202eb\nc""#)
            .unwrap();
        assert_eq!(m.sites, ["exemplo.com"]);
        assert_eq!(m.description, "ab c");
        for bad in [
            "localhost",
            "com",
            "127.0.0.1",
            "0x7f.1",
            "[::1]",
            "192.168.0.1:80",
            "",
        ] {
            assert!(
                manifest(&format!(r#","sites":["{bad}"]"#)).is_err(),
                "{bad}"
            );
        }
        for bad in ["", "..", "A", "a/b", "a.b", "con", "nul"] {
            assert!(check_id(bad).is_err(), "{bad}");
        }
        assert!(Manifest::parse(b"\xef\xbb\xbf{}").is_err());
        assert!(
            Manifest::parse(br#"{"id":"a","name":"A","version":"1","hooks":["on_add"]}"#).is_err(),
            "on_add sem site"
        );
    }

    #[test]
    fn only_declared_sites() {
        let m = manifest(r#","sites":["exemplo.com"]"#).unwrap();
        let covers = |u: &str| m.covers(&Url::parse(u).unwrap());
        assert!(covers("https://exemplo.com/a"));
        assert!(covers("http://api.exemplo.com/a"));
        assert!(!covers("https://outroexemplo.com/"));
        assert!(!covers("https://exemplo.com.br/"));
        assert!(!covers("https://exemplo.com@outro.com/"));
        assert!(!covers("ftp://exemplo.com/"));
    }

    #[test]
    fn local_addresses_are_refused() {
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.0.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "255.255.255.255",
            "224.0.0.1",
            "::1",
            "::",
            "fe80::1",
            "fd00::1",
            "::ffff:192.168.0.1",
            "64:ff9b::a00:1",
            "2002:7f00:1::",
        ] {
            assert!(!is_public(ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "8.8.8.8",
            "140.82.112.3",
            "2606:4700::1",
            "64:ff9b::808:808",
        ] {
            assert!(is_public(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn connection_headers_are_ours() {
        let one = |n: &str| plugin_headers(&BTreeMap::from([(n.to_owned(), "x".to_owned())]));
        assert!(one("Accept").is_ok());
        for bad in ["Host", "content-length", "Proxy-Authorization", "a b"] {
            assert!(one(bad).is_err(), "{bad}");
        }
    }
}
