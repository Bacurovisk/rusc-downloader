//! Tela "Regras automáticas": a lista e o painel "Nova regra" / "Editar regra".
//! Quem confere o que foi digitado é o núcleo; o painel só fecha quando ele aceita.

use crate::queues::queue_name;
use crate::{MainWindow, RuleForm, RuleItem};
use rusc_i18n::t;
use rusc_ipc::{FileKind, QueueId, QueueInfo, Request, Rule};
use slint::{ModelRc, SharedString, VecModel};
use std::cell::RefCell;

thread_local! {
    /// Regras como o núcleo as tem (só na thread da interface).
    static RULES: RefCell<Vec<Rule>> = const { RefCell::new(Vec::new()) };
}

/// Lista nova vinda do núcleo.
pub fn set(w: &MainWindow, rules: Vec<Rule>, queues: &[QueueInfo]) {
    RULES.set(rules);
    w.set_editing_rule(false);
    refresh(w, queues);
}

/// Refaz os textos (as regras ou os nomes das filas mudaram).
pub fn refresh(w: &MainWindow, queues: &[QueueInfo]) {
    RULES.with_borrow(|rules| {
        let items: Vec<RuleItem> = rules
            .iter()
            .map(|r| RuleItem {
                enabled: r.enabled,
                title: condition(r).into(),
                detail: effect(r, queues).into(),
            })
            .collect();
        w.set_rules(ModelRc::new(VecModel::from(items)));
        w.set_rules_summary(summary(rules).into());
    });
    // Com o painel aberto, trocar as opções mudaria a fila já escolhida.
    if !w.get_editing_rule() {
        let mut choices = vec![SharedString::from(t!("Não mudar"))];
        choices.extend(
            queues
                .iter()
                .map(|q| SharedString::from(queue_name(q.id, &q.name))),
        );
        w.set_rule_queue_choices(ModelRc::new(VecModel::from(choices)));
    }
}

/// Abre o painel. `index` fora da lista = regra nova.
pub fn edit(w: &MainWindow, index: i32, queues: &[QueueInfo]) {
    refresh(w, queues);
    let form = RULES.with_borrow(|rules| match at(rules, index) {
        Some(i) => form_of(i, &rules[i], queues),
        None => RuleForm {
            index: -1,
            ..Default::default()
        },
    });
    w.set_rule_form(form);
    w.set_editing_rule(true);
}

/// Pedido com a lista já alterada pelo painel.
pub fn save(form: &RuleForm, queues: &[QueueInfo]) -> Request {
    changed(|rules| {
        let mut rule = rule_of(form, queues);
        match at(rules, form.index) {
            Some(i) => {
                rule.enabled = rules[i].enabled;
                rules[i] = rule;
            }
            None => rules.push(rule),
        }
    })
}

pub fn toggle(index: i32, on: bool) -> Request {
    changed(|rules| {
        if let Some(i) = at(rules, index) {
            rules[i].enabled = on;
        }
    })
}

pub fn remove(index: i32) -> Request {
    changed(|rules| {
        if let Some(i) = at(rules, index) {
            rules.remove(i);
        }
    })
}

/// Troca a regra de lugar com a de cima ou a de baixo.
pub fn shift(index: i32, up: bool) -> Request {
    changed(|rules| {
        let other = if up { index - 1 } else { index + 1 };
        if let (Some(a), Some(b)) = (at(rules, index), at(rules, other)) {
            rules.swap(a, b);
        }
    })
}

fn changed(change: impl FnOnce(&mut Vec<Rule>)) -> Request {
    let mut rules = RULES.with_borrow(Clone::clone);
    change(&mut rules);
    Request::SetRules { rules }
}

fn at(rules: &[Rule], index: i32) -> Option<usize> {
    usize::try_from(index).ok().filter(|i| *i < rules.len())
}

fn form_of(index: usize, r: &Rule, queues: &[QueueInfo]) -> RuleForm {
    let kind = FileKind::ALL.iter().position(|k| *k == r.kind);
    let queue = r
        .queue_id
        .and_then(|id| queues.iter().position(|q| q.id == id))
        .map_or(0, |i| i + 1);
    let int = |n: usize| i32::try_from(n).unwrap_or(0);
    RuleForm {
        index: int(index),
        kind: int(kind.unwrap_or(0)),
        extensions: r.extensions.join(", ").into(),
        site: r.site.clone().into(),
        folder: r.folder.replace('/', "\\").into(),
        queue: int(queue),
    }
}

fn rule_of(f: &RuleForm, queues: &[QueueInfo]) -> Rule {
    let queue: Option<QueueId> = usize::try_from(f.queue)
        .ok()
        .and_then(|i| i.checked_sub(1))
        .and_then(|i| queues.get(i))
        .map(|q| q.id);
    Rule {
        enabled: true,
        kind: usize::try_from(f.kind)
            .ok()
            .and_then(|i| FileKind::ALL.get(i).copied())
            .unwrap_or_default(),
        extensions: f
            .extensions
            .split([',', ';', ' '])
            .filter(|e| !e.is_empty())
            .map(str::to_owned)
            .collect(),
        site: f.site.to_string(),
        folder: f.folder.to_string(),
        queue_id: queue,
    }
}

/// "Compactados de github.com".
fn condition(r: &Rule) -> String {
    let kind = match r.kind {
        FileKind::Any if r.site.is_empty() => t!("Qualquer arquivo"),
        FileKind::Any => t!("Tudo"),
        FileKind::Archive => t!("Compactados"),
        FileKind::Program => t!("Programas"),
        FileKind::DiskImage => t!("Imagens de disco"),
        FileKind::Video => t!("Vídeos"),
        FileKind::Audio => t!("Áudio"),
        FileKind::Document => t!("Documentos"),
        FileKind::Image => t!("Fotos e imagens"),
        FileKind::Other => t!(
            "Arquivos .{extensions}",
            extensions = r.extensions.join(", .")
        ),
    };
    if r.site.is_empty() {
        kind
    } else {
        t!("{kind} de {site}", kind, site = r.site)
    }
}

/// "Pasta Compactados · fila Noite".
fn effect(r: &Rule, queues: &[QueueInfo]) -> String {
    let mut parts = Vec::new();
    if !r.folder.is_empty() {
        parts.push(t!("subpasta {name}", name = r.folder.replace('/', "\\")));
    }
    if let Some(q) = queues.iter().find(|q| Some(q.id) == r.queue_id) {
        parts.push(t!("fila {name}", name = queue_name(q.id, &q.name)));
    }
    t!("Vai para: {list}", list = parts.join(" · "))
}

fn summary(rules: &[Rule]) -> String {
    match rules.iter().filter(|r| r.enabled).count() {
        0 => t!("nenhuma ligada"),
        1 => t!("1 ligada"),
        n => t!("{n} ligadas", n),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusc_ipc::{FinishAction, Schedule};

    fn queues() -> Vec<QueueInfo> {
        [(1, "Principal"), (4, "Noite")]
            .map(|(id, name)| QueueInfo {
                id,
                name: name.into(),
                max_concurrent: 1,
                schedule: Schedule::default(),
                open: true,
                forced: false,
                on_finish: FinishAction::Nothing,
            })
            .into()
    }

    fn rules_in(r: Request) -> Vec<Rule> {
        let Request::SetRules { rules } = r else {
            panic!("esperava set_rules");
        };
        rules
    }

    #[test]
    fn texts_and_form_roundtrip() {
        let rule = Rule {
            enabled: true,
            kind: FileKind::Other,
            extensions: vec!["srt".into(), "ass".into()],
            site: "exemplo.com".into(),
            folder: "Vídeos/Legendas".into(),
            queue_id: Some(4),
        };
        let qs = queues();
        assert_eq!(condition(&rule), "Arquivos .srt, .ass de exemplo.com");
        assert_eq!(
            effect(&rule, &qs),
            "Vai para: subpasta Vídeos\\Legendas · fila Noite"
        );
        let form = form_of(0, &rule, &qs);
        assert_eq!((form.queue, form.folder.as_str()), (2, "Vídeos\\Legendas"));
        let back = rule_of(&form, &qs);
        assert_eq!(back.extensions, rule.extensions);
        assert_eq!((back.kind, back.queue_id), (rule.kind, rule.queue_id));
    }

    #[test]
    fn edits_the_whole_list() {
        let form = |site: &str, index| RuleForm {
            index,
            site: site.into(),
            folder: "A".into(),
            ..Default::default()
        };
        let sites = |r: &[Rule]| r.iter().map(|r| r.site.clone()).collect::<Vec<_>>();
        for site in ["a.com", "b.com"] {
            RULES.set(rules_in(save(&form(site, -1), &[])));
        }
        assert_eq!(sites(&rules_in(shift(1, true))), ["b.com", "a.com"]);
        assert_eq!(sites(&rules_in(shift(1, false))), ["a.com", "b.com"]);
        assert_eq!(sites(&rules_in(remove(0))), ["b.com"]);
        RULES.set(rules_in(toggle(0, false)));
        // Editar não religa uma regra desligada.
        let edited = rules_in(save(&form("c.com", 0), &[]));
        assert_eq!(sites(&edited), ["c.com", "b.com"]);
        assert!(!edited[0].enabled && edited[1].enabled);
        assert_eq!(summary(&edited), "1 ligada");
    }
}
