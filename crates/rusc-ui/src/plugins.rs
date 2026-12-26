//! Tela "Plugins": a lista, o painel que pede a aprovação do usuário e o das
//! opções de cada um. Quem confere e grava tudo é o núcleo.

use crate::{MainWindow, PluginAsk, PluginFieldItem, PluginItem};
use rusc_i18n::{t, tr};
use rusc_ipc::{PluginInfo, Request};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::cell::RefCell;
use std::path::PathBuf;

/// Painel aberto (`plugin-panel` na janela).
const CLOSED: i32 = 0;
const ASKING: i32 = 1;
const FIELDS: i32 = 2;

/// O que acontece se o usuário confirmar o painel.
#[derive(Clone)]
enum Ask {
    Install {
        id: String,
        path: String,
        hash: String,
    },
    Enable {
        id: String,
        hash: String,
    },
    Remove {
        id: String,
    },
}

#[derive(Default)]
struct State {
    plugins: Vec<PluginInfo>,
    /// `.zip` à espera da conferência do núcleo.
    picked: Option<String>,
    ask: Option<Ask>,
    /// Plugin com as opções abertas.
    editing: Option<String>,
    /// Recém-aprovado: se tiver opções vazias, elas abrem em seguida.
    approved: Option<String>,
}

thread_local! {
    /// Só na thread da interface.
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Lista nova vinda do núcleo. `reply`: em resposta a um pedido da janela (que
/// deu certo, então o painel fecha), e não um aviso avulso.
pub fn set(w: &MainWindow, list: Vec<PluginInfo>, reply: bool) {
    w.set_plugins(ModelRc::new(VecModel::from(
        list.iter().map(item_of).collect::<Vec<_>>(),
    )));
    w.set_plugins_summary(summary(&list).into());
    let approved = STATE.with_borrow_mut(|s| {
        s.plugins = list;
        reply.then(|| s.approved.take()).flatten()
    });
    if reply {
        close(w);
    }
    if let Some(p) = approved.and_then(|id| find(&id))
        && !p.fields.is_empty()
        && p.fields.iter().all(|f| f.value.is_empty())
    {
        configure(w, &p.id);
    }
}

/// O idioma mudou.
pub fn refresh(w: &MainWindow) {
    let list = STATE.with_borrow(|s| s.plugins.clone());
    set(w, list, false);
}

pub fn close(w: &MainWindow) {
    STATE.with_borrow_mut(|s| {
        s.ask = None;
        s.editing = None;
    });
    w.set_plugin_panel(CLOSED);
}

/// Abre a janela do sistema para escolher o `.zip`; `picked` recebe o caminho.
pub fn pick(w: &MainWindow, picked: impl FnOnce(PathBuf) + Send + 'static) {
    let dialog = dialog(w);
    // Em outra thread: a janela de escolha tem o próprio ciclo de mensagens.
    std::thread::spawn(move || {
        if let Some(path) = dialog() {
            picked(path);
        }
    });
}

/// Começa na pasta dos plugins que vêm com o Rusc.
fn official_dir() -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.with_file_name("plugins");
    dir.is_dir().then_some(dir)
}

#[cfg(windows)]
fn dialog(w: &MainWindow) -> impl FnOnce() -> Option<PathBuf> + Send + 'static {
    let mut dialog = rfd::FileDialog::new()
        .set_title(t!("Instalar plugin"))
        .add_filter(t!("Plugin do Rusc (.zip ou plugin.json)"), &["zip", "json"])
        .set_parent(&w.window().window_handle());
    if let Some(dir) = official_dir() {
        dialog = dialog.set_directory(dir);
    }
    move || dialog.pick_file()
}

/// Fora do Windows (só desenvolvimento), o `zenity`, se houver.
#[cfg(not(windows))]
fn dialog(w: &MainWindow) -> impl FnOnce() -> Option<PathBuf> + Send + 'static {
    let _ = w.window();
    || {
        let mut cmd = std::process::Command::new("zenity");
        cmd.args(["--file-selection", "--file-filter=*.zip *.json"]);
        if let Some(dir) = official_dir() {
            cmd.current_dir(dir);
        }
        let out = cmd.output().ok()?.stdout;
        let path = String::from_utf8(out).ok()?.trim().to_owned();
        (!path.is_empty()).then(|| path.into())
    }
}

/// Pedido para o núcleo ler o `.zip` escolhido.
pub fn inspect(path: PathBuf) -> Request {
    let path = path.to_string_lossy().into_owned();
    STATE.with_borrow_mut(|s| s.picked = Some(path.clone()));
    Request::InspectPlugin { path }
}

/// O núcleo leu o `.zip`: mostra o que o plugin pode fazer.
pub fn preview(w: &MainWindow, p: &PluginInfo) {
    let Some(path) = STATE.with_borrow_mut(|s| s.picked.take()) else {
        return;
    };
    let title = match &p.installed {
        None => t!(
            "Instalar \"{name}\" {version}?",
            name = tr(&p.name),
            version = p.version
        ),
        Some(old) if *old == p.version => {
            t!("Reinstalar \"{name}\" {old}?", name = tr(&p.name), old)
        }
        Some(old) => t!(
            "Trocar \"{name}\" {old} pela versão {version}?",
            name = tr(&p.name),
            old,
            version = p.version
        ),
    };
    let ask = Ask::Install {
        id: p.id.clone(),
        path,
        hash: p.hash.clone(),
    };
    open(w, ask, title, permissions(p), t!("Instalar e ligar"));
}

/// Caixa de seleção. Ligar algo que o usuário ainda não aprovou abre o painel.
pub fn toggle(w: &MainWindow, id: &str, on: bool) -> Option<Request> {
    let p = find(id)?;
    if on && p.changed {
        // Desfaz a marca: só liga depois da aprovação.
        refresh(w);
        let ask = Ask::Enable {
            id: p.id.clone(),
            hash: p.hash.clone(),
        };
        let title = t!(
            "Ligar \"{name}\" {version}?",
            name = tr(&p.name),
            version = p.version
        );
        open(w, ask, title, permissions(&p), t!("Ligar"));
        return None;
    }
    Some(Request::EnablePlugin {
        id: p.id,
        enabled: on,
        hash: p.hash,
    })
}

pub fn ask_remove(w: &MainWindow, id: &str) {
    let Some(p) = find(id) else { return };
    let title = t!("Remover \"{name}\"?", name = tr(&p.name));
    let text = t!("A pasta dele e as opções que você preencheu são apagadas.");
    open(w, Ask::Remove { id: p.id }, title, text, t!("Remover"));
}

/// O usuário confirmou o painel.
pub fn confirm() -> Option<Request> {
    STATE.with_borrow_mut(|s| {
        Some(match s.ask.clone()? {
            Ask::Install { id, path, hash } => {
                s.approved = Some(id);
                Request::InstallPlugin { path, hash }
            }
            Ask::Enable { id, hash } => {
                s.approved = Some(id.clone());
                Request::EnablePlugin {
                    id,
                    enabled: true,
                    hash,
                }
            }
            Ask::Remove { id } => Request::RemovePlugin { id },
        })
    })
}

/// Abre as opções do plugin.
pub fn configure(w: &MainWindow, id: &str) {
    let Some(p) = find(id) else { return };
    let fields: Vec<PluginFieldItem> = p
        .fields
        .iter()
        .map(|f| PluginFieldItem {
            key: f.key.as_str().into(),
            label: tr(&f.label).into(),
            secret: f.secret,
            value: f.value.as_str().into(),
        })
        .collect();
    STATE.with_borrow_mut(|s| s.editing = Some(p.id));
    w.set_plugin_ask(PluginAsk {
        title: t!("Opções de \"{name}\"", name = tr(&p.name)).into(),
        ..Default::default()
    });
    w.set_plugin_fields(ModelRc::new(VecModel::from(fields)));
    w.set_plugin_panel(FIELDS);
}

/// Pedido com as opções preenchidas no painel.
pub fn save(w: &MainWindow) -> Option<Request> {
    let id = STATE.with_borrow(|s| s.editing.clone())?;
    let values = w
        .get_plugin_fields()
        .iter()
        .map(|f| (f.key.to_string(), f.value.to_string()))
        .collect();
    Some(Request::SetPluginSettings { id, values })
}

fn find(id: &str) -> Option<PluginInfo> {
    STATE.with_borrow(|s| s.plugins.iter().find(|p| p.id == id).cloned())
}

fn open(w: &MainWindow, ask: Ask, title: String, text: String, confirm: String) {
    STATE.with_borrow_mut(|s| {
        s.ask = Some(ask);
        s.editing = None;
        s.approved = None;
    });
    w.set_plugin_ask(PluginAsk {
        title: title.into(),
        text: text.into(),
        confirm: confirm.into(),
    });
    w.set_plugin_panel(ASKING);
}

fn item_of(p: &PluginInfo) -> PluginItem {
    let title = if p.version.is_empty() {
        tr(&p.name)
    } else {
        format!("{} {}", tr(&p.name), p.version)
    };
    let waiting = p.changed && p.error.is_none();
    PluginItem {
        id: p.id.as_str().into(),
        title: title.into(),
        detail: match &p.error {
            Some(e) => t!("Erro: {e}", e),
            None if waiting => t!("Novo ou alterado: marque para ver o que ele pode fazer"),
            None => tr(&p.description),
        }
        .into(),
        failed: p.error.is_some(),
        enabled: p.enabled,
        // Sem versão, os arquivos nem puderam ser lidos.
        usable: !p.version.is_empty(),
        configurable: !p.fields.is_empty(),
    }
}

/// O que o plugin pode fazer, em frases.
fn permissions(p: &PluginInfo) -> String {
    let sites = p.sites.join(", ");
    let mut lines = Vec::new();
    if !p.author.is_empty() {
        lines.push(t!(
            "Autor, segundo o próprio plugin: {author}.",
            author = p.author
        ));
    }
    if p.on_add {
        lines.push(t!(
            "• Vê os links de {sites} que você adiciona e pode trocá-los por outros.",
            sites
        ));
    }
    if p.on_finish {
        lines.push(t!(
            "• Fica sabendo o nome, o tamanho e o site de cada download concluído."
        ));
    }
    if p.sites.is_empty() {
        lines.push(t!("• Não acessa nenhum site."));
    } else {
        lines.push(t!("• Acessa {sites} e pode enviar dados para lá.", sites));
    }
    lines.push(t!(
        "Ele não vê seus arquivos, cookies, senhas nem links de outros sites. \
            Só instale plugins de quem você confia."
    ));
    lines.join("\n")
}

fn summary(list: &[PluginInfo]) -> String {
    match list.iter().filter(|p| p.enabled).count() {
        0 => t!("nenhum ligado"),
        1 => t!("1 ligado"),
        n => t!("{n} ligados", n),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugin() -> PluginInfo {
        PluginInfo {
            id: "a".into(),
            name: "A".into(),
            version: "1.0".into(),
            description: "Faz algo".into(),
            sites: vec!["a.com".into(), "b.org".into()],
            enabled: true,
            ..PluginInfo::default()
        }
    }

    #[test]
    fn says_everything_the_plugin_can_do() {
        let mut p = plugin();
        p.on_add = true;
        let text = permissions(&p);
        assert!(text.contains("Vê os links de a.com, b.org"));
        assert!(text.contains("Acessa a.com, b.org"));
        assert!(!text.contains("concluído"));
        p.on_add = false;
        p.on_finish = true;
        p.sites.clear();
        let text = permissions(&p);
        assert!(text.contains("concluído") && text.contains("Não acessa"));
        assert!(!text.contains("Vê os links"));
    }

    #[test]
    fn rows() {
        let mut p = plugin();
        let row = item_of(&p);
        assert_eq!(
            (row.title.as_str(), row.detail.as_str()),
            ("A 1.0", "Faz algo")
        );
        assert_eq!(summary(&[p.clone(), p.clone()]), "2 ligados");
        p.enabled = false;
        p.changed = true;
        assert!(item_of(&p).detail.starts_with("Novo ou alterado"));
        assert_eq!(summary(&[p.clone()]), "nenhum ligado");
        p.error = Some("falta o main.lua".into());
        let row = item_of(&p);
        assert!(row.failed && row.detail.contains("main.lua"));
    }
}
