//! Lista de downloads e filas como a janela mostra: filtro por fila, mais novos
//! no topo, vez de cada um na fila, resumo da fila selecionada e o painel "Nova fila" / "Editar fila".

use crate::search::{self, Search};
use crate::{
    DownloadItem, MainWindow, QueueForm, QueueItem, file_path, finish, format, to_item, video,
};
use rusc_i18n::{n_, t, tr};
use rusc_ipc::{
    DownloadId, DownloadInfo, DownloadStatus, FinishAction, MAIN_QUEUE, MINUTES_PER_DAY,
    QueueConfig, QueueId, QueueInfo, Schedule, ToolUpdate, ToolsInfo, days,
};
use slint::{Model, ModelRc, SharedString, VecModel};
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;

/// Primeira opção do seletor de filas.
const ALL_QUEUES: &str = n_!("Todas as filas");

/// Nome com que o núcleo cria a fila Principal.
const MAIN_NAME: &str = n_!("Principal");

/// Nome para mostrar: o da Principal é traduzido, se o usuário não o trocou.
pub fn queue_name(id: QueueId, name: &str) -> String {
    if id == MAIN_QUEUE && name == MAIN_NAME {
        tr(MAIN_NAME)
    } else {
        name.to_owned()
    }
}

/// Estado da lista na thread da interface.
pub struct View {
    pub model: Rc<VecModel<DownloadItem>>,
    pub queue_items: Rc<VecModel<QueueItem>>,
    pub queue_choices: Rc<VecModel<SharedString>>,
    /// "Qualquer data" e os meses que têm downloads.
    pub month_choices: Rc<VecModel<SharedString>>,
    /// Os mesmos meses, sem a primeira opção.
    months: Vec<search::Month>,
    /// O que está sendo procurado (vazio = mostra tudo).
    search: Search,
    pub queues: Vec<QueueInfo>,
    /// Fila mostrada (`None` = todas). Downloads novos vão para ela.
    pub filter: Option<QueueId>,
    /// "Nova fila" foi salva: selecionar a fila quando ela chegar.
    pub select_new_queue: bool,
    /// Todos os downloads, do mais novo para o mais antigo (id decrescente).
    /// A ordem em que a fila baixa é outra: `position`, mostrada como a vez.
    infos: Vec<DownloadInfo>,
    /// Ids na mesma ordem das linhas de `model`.
    visible: Vec<DownloadId>,
    /// Concluídos cujo arquivo não está mais na pasta (ver `missing.rs`).
    missing: HashSet<DownloadId>,
    /// Componentes de vídeo (`None` = o núcleo ainda não disse).
    tools: Option<ToolsInfo>,
    /// "Agora não": a faixa volta quando outro vídeo entrar na fila.
    tools_dismissed: bool,
    /// "Agora não" para estas versões novas; a faixa volta se sair outra.
    updates_dismissed: Vec<ToolUpdate>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            model: Rc::new(VecModel::default()),
            queue_items: Rc::new(VecModel::default()),
            queue_choices: Rc::new(VecModel::from(vec![SharedString::from(tr(ALL_QUEUES))])),
            month_choices: Rc::new(VecModel::from(vec![SharedString::from(tr(
                search::ANY_DATE,
            ))])),
            months: Vec::new(),
            search: Search::new("", None, format::date_order()),
            queues: Vec::new(),
            filter: None,
            select_new_queue: false,
            infos: Vec::new(),
            visible: Vec::new(),
            missing: HashSet::new(),
            tools: None,
            tools_dismissed: false,
            updates_dismissed: Vec::new(),
        }
    }
}

/// Ordem em que a fila baixa.
fn turn(d: &DownloadInfo) -> (i64, DownloadId) {
    (d.position, d.id)
}

/// O que muda a vez dos outros: fila e posição de quem está esperando.
fn waiting_at(d: &DownloadInfo) -> Option<(QueueId, i64)> {
    (d.status == DownloadStatus::Queued).then_some((d.queue_id, d.position))
}

impl View {
    fn shows(&self, d: &DownloadInfo) -> bool {
        self.filter.is_none_or(|q| d.queue_id == q) && self.search.matches(d)
    }

    fn item(&self, d: &DownloadInfo) -> DownloadItem {
        // Na visão "Todas", diz de que fila é (se houver mais de uma).
        let queue_name = (self.filter.is_none() && self.queues.len() > 1)
            .then(|| self.queues.iter().find(|q| q.id == d.queue_id))
            .flatten()
            .map(|q| queue_name(q.id, &q.name));
        let missing = d.status == DownloadStatus::Completed && self.missing.contains(&d.id);
        to_item(
            d,
            queue_name.as_deref(),
            self.place(d),
            self.tools_ready(),
            missing,
        )
    }

    /// Arquivos dos downloads concluídos, do mais novo para o mais antigo.
    pub fn completed_files(&self) -> Vec<(DownloadId, PathBuf)> {
        self.infos
            .iter()
            .filter(|d| d.status == DownloadStatus::Completed && !d.file_name.is_empty())
            .map(|d| (d.id, file_path(d)))
            .collect()
    }

    /// Arquivos sumiram ou voltaram: refaz só as linhas deles.
    pub fn set_missing(&mut self, missing: HashSet<DownloadId>) {
        let old = std::mem::replace(&mut self.missing, missing);
        for id in old.symmetric_difference(&self.missing) {
            let info = self.infos.iter().find(|d| d.id == *id);
            let row = self.visible.iter().position(|v| v == id);
            if let (Some(d), Some(row)) = (info, row) {
                self.model.set_row_data(row, self.item(d));
            }
        }
    }

    /// Vez na fila (1 = o próximo). Vídeo sem os componentes não conta: a fila
    /// passa por cima dele.
    fn place(&self, d: &DownloadInfo) -> Option<usize> {
        let ready = self.tools_ready();
        let waits =
            |x: &DownloadInfo| x.status == DownloadStatus::Queued && (ready || x.video.is_none());
        waits(d).then(|| {
            let ahead = |x: &&DownloadInfo| {
                x.queue_id == d.queue_id && x.id != d.id && waits(x) && turn(x) < turn(d)
            };
            1 + self.infos.iter().filter(ahead).count()
        })
    }

    /// Alguém entrou, saiu ou mudou de lugar: atualiza a vez de quem espera.
    fn refresh_places(&self) {
        // `visible` segue a mesma ordem de `infos`.
        let shown = self.infos.iter().filter(|d| self.shows(d));
        for (row, d) in shown.enumerate() {
            if d.status == DownloadStatus::Queued {
                self.model.set_row_data(row, self.item(d));
            }
        }
    }

    fn tools_ready(&self) -> bool {
        self.tools.as_ref().is_none_or(|t| t.missing.is_empty())
    }

    /// Mostra ou esconde a faixa dos componentes de vídeo.
    fn refresh_tools(&self, w: &MainWindow) {
        if let Some(t) = &self.tools {
            let needed = !self.tools_dismissed && self.infos.iter().any(video::is_waiting);
            let news = t.updates != self.updates_dismissed;
            video::show_tools(w, t, needed, news);
        }
    }

    pub fn set_tools(&mut self, w: &MainWindow, tools: ToolsInfo) {
        let was_ready = self.tools_ready();
        self.tools = Some(tools);
        if self.tools_ready() != was_ready {
            self.rebuild();
        }
        self.refresh_tools(w);
    }

    pub fn dismiss_tools(&mut self, w: &MainWindow) {
        match &self.tools {
            Some(t) if t.missing.is_empty() => self.updates_dismissed = t.updates.clone(),
            _ => self.tools_dismissed = true,
        }
        self.refresh_tools(w);
    }

    /// Refaz as linhas visíveis (filtro, ordem ou nomes de fila mudaram).
    fn rebuild(&mut self) {
        let shown: Vec<&DownloadInfo> = self.infos.iter().filter(|d| self.shows(d)).collect();
        self.visible = shown.iter().map(|d| d.id).collect();
        let items: Vec<DownloadItem> = shown.iter().map(|d| self.item(d)).collect();
        self.model.set_vec(items);
    }

    pub fn replace(&mut self, w: &MainWindow, mut list: Vec<DownloadInfo>) {
        list.sort_by_key(|d| std::cmp::Reverse(d.id));
        self.infos = list;
        self.rebuild();
        self.refresh_months(w);
        self.refresh_tools(w);
    }

    /// Texto ou mês da busca mudou (`month`: 0 = qualquer data).
    pub fn set_search(&mut self, text: &str, month: usize) {
        let month = month.checked_sub(1).and_then(|i| self.months.get(i));
        let search = Search::new(text, month.copied(), format::date_order());
        if search != self.search {
            self.search = search;
            self.rebuild();
        }
    }

    fn refresh_month_choices(&self) {
        let mut choices = vec![SharedString::from(tr(search::ANY_DATE))];
        choices.extend(self.months.iter().map(|m| search::month_name(*m).into()));
        self.month_choices.set_vec(choices);
    }

    /// O idioma mudou: refaz tudo o que tem texto.
    pub fn relabel(&mut self, w: &MainWindow) {
        // Os seletores só refazem o texto à mostra quando o modelo é outro.
        self.queue_choices = Rc::default();
        self.month_choices = Rc::default();
        w.set_queue_choices(ModelRc::from(self.queue_choices.clone()));
        w.set_month_choices(ModelRc::from(self.month_choices.clone()));
        self.refresh_month_choices();
        self.refresh_queue_models();
        self.refresh_queue_bar(w);
        self.refresh_tools(w);
        self.rebuild();
    }

    /// Entraram ou saíram downloads: refaz a lista de meses da busca.
    fn refresh_months(&mut self, w: &MainWindow) {
        let months = search::months(&self.infos);
        if months == self.months {
            return;
        }
        self.months = months;
        self.refresh_month_choices();
        let chosen = self.search.month;
        let index = chosen.and_then(|m| self.months.iter().position(|x| *x == m));
        if chosen.is_some() && index.is_none() {
            // O último download daquele mês foi removido.
            self.search.month = None;
            self.rebuild();
        }
        w.set_search_month(index.and_then(|i| i32::try_from(i + 1).ok()).unwrap_or(0));
    }

    pub fn upsert(&mut self, w: &MainWindow, info: DownloadInfo) {
        let old = self.infos.iter().find(|d| d.id == info.id);
        let was_waiting = old.is_some_and(video::is_waiting);
        let waiting = video::is_waiting(&info);
        let is_new = old.is_none();
        self.upsert_row(info);
        if is_new {
            self.refresh_months(w);
        }
        if waiting != was_waiting {
            if waiting {
                self.tools_dismissed = false;
            }
            self.refresh_tools(w);
        }
    }

    fn upsert_row(&mut self, info: DownloadInfo) {
        let id = info.id;
        let now = waiting_at(&info);
        let before = match self.infos.binary_search_by(|d| id.cmp(&d.id)) {
            Ok(i) => {
                let old = std::mem::replace(&mut self.infos[i], info);
                let info = &self.infos[i];
                let row = self.visible.iter().position(|&v| v == id);
                // Entrou ou saiu do filtro ou da busca (o nome chega depois).
                if old.queue_id != info.queue_id || row.is_some() != self.shows(info) {
                    self.rebuild();
                    return;
                }
                if let Some(row) = row {
                    self.model.set_row_data(row, self.item(info));
                }
                waiting_at(&old)
            }
            Err(i) => {
                self.infos.insert(i, info);
                let info = &self.infos[i];
                if self.shows(info) {
                    let row = self.visible.partition_point(|&v| v > id);
                    self.model.insert(row, self.item(info));
                    self.visible.insert(row, id);
                }
                None
            }
        };
        // Caso comum (progresso): a vez dos outros não muda.
        if before != now {
            self.refresh_places();
        }
    }

    pub fn remove(&mut self, w: &MainWindow, id: DownloadId) {
        self.remove_row(id);
        self.refresh_months(w);
        self.refresh_tools(w);
    }

    fn remove_row(&mut self, id: DownloadId) {
        let Some(i) = self.infos.iter().position(|d| d.id == id) else {
            return;
        };
        let old = self.infos.remove(i);
        if let Some(row) = self.visible.iter().position(|&v| v == id) {
            self.visible.remove(row);
            self.model.remove(row);
        }
        if waiting_at(&old).is_some() {
            self.refresh_places();
        }
    }

    pub fn selected_queue(&self) -> Option<&QueueInfo> {
        let id = self.filter?;
        self.queues.iter().find(|q| q.id == id)
    }

    /// Escolha no seletor: 0 = todas, `n` = n-ésima fila.
    pub fn select(&mut self, w: &MainWindow, index: usize) {
        self.filter = index
            .checked_sub(1)
            .and_then(|i| self.queues.get(i))
            .map(|q| q.id);
        self.refresh_queue_bar(w);
        self.rebuild();
    }

    fn refresh_queue_models(&self) {
        self.queue_items.set_vec(
            self.queues
                .iter()
                .map(|q| QueueItem {
                    id: i32::try_from(q.id).unwrap_or(i32::MAX),
                    name: queue_name(q.id, &q.name).into(),
                })
                .collect::<Vec<_>>(),
        );
        let mut choices = vec![SharedString::from(tr(ALL_QUEUES))];
        choices.extend(
            self.queues
                .iter()
                .map(|q| SharedString::from(queue_name(q.id, &q.name))),
        );
        self.queue_choices.set_vec(choices);
    }

    /// Seletor, resumo e botão "Iniciar agora" da fila selecionada.
    pub fn refresh_queue_bar(&self, w: &MainWindow) {
        let index = self
            .filter
            .and_then(|id| self.queues.iter().position(|q| q.id == id))
            .map_or(0, |i| i + 1);
        w.set_queue_index(i32::try_from(index).unwrap_or(0));
        let q = self.selected_queue();
        w.set_queue_summary(q.map_or_else(|| all_summary(&self.queues), summary).into());
        w.set_can_start_queue_now(q.is_some_and(|q| !q.open));
    }

    pub fn set_queues(&mut self, w: &MainWindow, mut list: Vec<QueueInfo>) {
        list.sort_by_key(|q| q.id);
        self.queues = list;
        if self.selected_queue().is_none() {
            self.filter = None;
        }
        self.refresh_queue_models();
        self.refresh_queue_bar(w);
        self.rebuild();
    }

    pub fn upsert_queue(&mut self, w: &MainWindow, q: QueueInfo) {
        let id = q.id;
        let names_changed = match self.queues.iter_mut().find(|x| x.id == id) {
            Some(old) => {
                let renamed = old.name != q.name;
                *old = q;
                renamed
            }
            None => {
                self.queues.push(q);
                self.queues.sort_by_key(|q| q.id);
                if std::mem::take(&mut self.select_new_queue) {
                    self.filter = Some(id);
                }
                true
            }
        };
        if names_changed {
            self.refresh_queue_models();
            self.rebuild();
        }
        self.refresh_queue_bar(w);
    }

    pub fn remove_queue(&mut self, w: &MainWindow, id: QueueId) {
        self.queues.retain(|q| q.id != id);
        if self.filter == Some(id) {
            self.filter = None;
        }
        self.refresh_queue_models();
        self.refresh_queue_bar(w);
        self.rebuild();
    }
}

fn hhmm(minutes: u16) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// "todos os dias", "seg a sex", "sáb e dom" ou a lista ("seg, qua, sex").
pub fn days_text(bits: u8) -> String {
    const NAMES: [&str; 7] = [
        n_!("seg"),
        n_!("ter"),
        n_!("qua"),
        n_!("qui"),
        n_!("sex"),
        n_!("sáb"),
        n_!("dom"),
    ];
    match bits & days::ALL {
        days::ALL => t!("todos os dias"),
        days::WEEKDAYS => t!("seg a sex"),
        b if b == days::SATURDAY | days::SUNDAY => t!("sáb e dom"),
        0 => t!("nenhum dia"),
        b => NAMES
            .iter()
            .enumerate()
            .filter(|(i, _)| b & (1 << i) != 0)
            .map(|(_, n)| tr(n))
            .collect::<Vec<_>>()
            .join(", "),
    }
}

/// Rodapé em "Todas as filas": lembra das filas que mexem no PC ao terminar.
fn all_summary(queues: &[QueueInfo]) -> String {
    queues
        .iter()
        .filter(|q| q.on_finish != FinishAction::Nothing)
        .map(|q| {
            t!(
                "{name}: {action} ao terminar",
                name = queue_name(q.id, &q.name),
                action = finish::verb(q.on_finish)
            )
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Resumo da fila: "Até 2 por vez · seg a sex, 01:00–07:00 · aguardando o horário".
/// Com ação ao terminar, ela vem no começo: é o que não pode ser cortado.
pub fn summary(q: &QueueInfo) -> String {
    let mut limit = t!("Até {max} por vez", max = q.max_concurrent);
    if q.on_finish != FinishAction::Nothing {
        limit = t!(
            "Ao terminar: {action} · {limit}",
            action = finish::verb(q.on_finish),
            limit
        );
    }
    let s = q.schedule;
    if !s.enabled {
        return t!("{limit} · sem horário", limit);
    }
    let state = if q.forced {
        t!("iniciada fora do horário")
    } else if q.open {
        t!("no horário")
    } else {
        t!("aguardando o horário")
    };
    format!(
        "{limit} · {}, {}–{} · {state}",
        days_text(s.days),
        hhmm(s.start),
        hhmm(s.stop)
    )
}

/// Lê um horário digitado: "01:30", "1:30", "1h30", "0130", "130" ou "1" (= 01:00).
/// Devolve minutos desde a meia-noite.
pub fn parse_time(text: &str) -> Option<u16> {
    let t = text.trim().to_lowercase();
    let (h, m) = match t.split_once([':', 'h', '.']) {
        Some((h, m)) => (h.trim(), if m.trim().is_empty() { "0" } else { m.trim() }),
        None if t.len() > 2 => t.split_at(t.len() - 2),
        None => (t.as_str(), "0"),
    };
    let all_digits =
        |s: &str| !s.is_empty() && s.len() <= 2 && s.bytes().all(|b| b.is_ascii_digit());
    if !all_digits(h) || !all_digits(m) {
        return None;
    }
    let (h, m): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

fn form_from(id: QueueId, name: &str, max: u32, s: Schedule, on_finish: FinishAction) -> QueueForm {
    let on_finish = FinishAction::ALL.iter().position(|a| *a == on_finish);
    let days: Vec<bool> = (0..7).map(|i| s.days & (1 << i) != 0).collect();
    QueueForm {
        id: i32::try_from(id).unwrap_or(0),
        name: name.into(),
        max: i32::try_from(max).unwrap_or(1),
        scheduled: s.enabled,
        start: hhmm(s.start.min(MINUTES_PER_DAY - 1)).into(),
        stop: hhmm(s.stop.min(MINUTES_PER_DAY - 1)).into(),
        days: ModelRc::new(VecModel::from(days)),
        on_finish: on_finish.and_then(|i| i32::try_from(i).ok()).unwrap_or(0),
    }
}

/// Painel vazio para "Nova fila" (horário sugerido: madrugada, todos os dias).
pub fn new_form() -> QueueForm {
    form_from(0, "", 2, Schedule::default(), FinishAction::Nothing)
}

pub fn form_of(q: &QueueInfo) -> QueueForm {
    form_from(
        q.id,
        &queue_name(q.id, &q.name),
        q.max_concurrent,
        q.schedule,
        q.on_finish,
    )
}

/// Valida o painel. O núcleo valida de novo; aqui é para o painel não fechar
/// com um erro simples.
pub fn config_of(f: &QueueForm, queues: &[QueueInfo]) -> Result<QueueConfig, String> {
    let name = f.name.trim().to_owned();
    if name.is_empty() {
        return Err(t!("dê um nome para a fila"));
    }
    let id = QueueId::from(f.id);
    let name = if id == MAIN_QUEUE && name == tr(MAIN_NAME) {
        MAIN_NAME.to_owned()
    } else {
        name
    };
    if queues
        .iter()
        .any(|q| q.id != id && queue_name(q.id, &q.name).to_lowercase() == name.to_lowercase())
    {
        return Err(t!("já existe uma fila chamada \"{name}\"", name));
    }
    // Sem horário ligado, um campo inválido não impede salvar (mantém o padrão).
    let time = |text: &str, label: String, default: u16| match parse_time(text) {
        Some(m) => Ok(m),
        None if !f.scheduled => Ok(default),
        None => Err(t!(
            "horário de {label} inválido: \"{text}\" (use HH:MM, ex.: 01:30)",
            label,
            text = text.trim()
        )),
    };
    let defaults = Schedule::default();
    let start = time(&f.start, t!("início"), defaults.start)?;
    let stop = time(&f.stop, t!("fim"), defaults.stop)?;
    let days = f
        .days
        .iter()
        .take(7)
        .enumerate()
        .fold(0u8, |acc, (i, on)| if on { acc | (1 << i) } else { acc });
    if f.scheduled && days == 0 {
        return Err(t!("marque pelo menos um dia da semana"));
    }
    Ok(QueueConfig {
        name,
        max_concurrent: u32::try_from(f.max.clamp(1, 20)).unwrap_or(1),
        schedule: Schedule {
            enabled: f.scheduled,
            start,
            stop,
            days,
        },
        on_finish: usize::try_from(f.on_finish)
            .ok()
            .and_then(|i| FinishAction::ALL.get(i).copied())
            .unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queue(id: QueueId, name: &str) -> QueueInfo {
        QueueInfo {
            id,
            name: name.into(),
            max_concurrent: 2,
            schedule: Schedule {
                enabled: true,
                start: 60,
                stop: 7 * 60,
                days: days::WEEKDAYS,
            },
            open: false,
            forced: false,
            on_finish: FinishAction::Nothing,
        }
    }

    #[test]
    fn days_and_summary() {
        assert_eq!(days_text(days::ALL), "todos os dias");
        assert_eq!(days_text(days::WEEKDAYS), "seg a sex");
        assert_eq!(days_text(days::SATURDAY | days::SUNDAY), "sáb e dom");
        assert_eq!(
            days_text(days::MONDAY | days::WEDNESDAY | days::SUNDAY),
            "seg, qua, dom"
        );
        let q = queue(2, "Noite");
        assert_eq!(
            summary(&q),
            "Até 2 por vez · seg a sex, 01:00–07:00 · aguardando o horário"
        );
        let mut free = q.clone();
        free.schedule.enabled = false;
        assert_eq!(summary(&free), "Até 2 por vez · sem horário");
        assert_eq!(all_summary(&[q.clone(), free.clone()]), "");
        free.on_finish = FinishAction::Shutdown;
        assert_eq!(
            summary(&free),
            "Ao terminar: desligar o PC · Até 2 por vez · sem horário"
        );
        assert_eq!(all_summary(&[q, free]), "Noite: desligar o PC ao terminar");
        assert_eq!(parse_time("01:30"), Some(90));
        assert_eq!(parse_time(" 1:07 "), Some(67));
        assert_eq!(parse_time("1h30"), Some(90));
        assert_eq!(parse_time("23h"), Some(23 * 60));
        assert_eq!(parse_time("0130"), Some(90));
        assert_eq!(parse_time("930"), Some(9 * 60 + 30));
        assert_eq!(parse_time("7"), Some(7 * 60));
        assert_eq!(parse_time("23:59"), Some(23 * 60 + 59));
        for bad in ["", "24:00", "12:60", "ab", "1:2:3", "12345", "-1"] {
            assert_eq!(parse_time(bad), None, "{bad}");
        }
    }

    fn download(id: DownloadId, status: &str) -> DownloadInfo {
        serde_json::from_value(serde_json::json!({
            "id": id, "url": "http://x/a", "file_name": format!("{id}"), "dir": "", "total_size": null,
            "downloaded": 0, "status": status, "speed": 0, "connections": 4, "resumable": false,
            "error": null, "created_at": 0, "queue_id": 1, "position": id
        }))
        .unwrap()
    }

    /// (nome, vez) de cada linha, de cima para baixo.
    fn rows(v: &View) -> Vec<(String, String)> {
        let row = |i: DownloadItem| {
            let place = i.detail.split(" · ").next().unwrap().to_owned();
            (i.name.to_string(), place)
        };
        v.model.iter().map(row).collect()
    }

    fn expect(v: &View, want: &[(&str, &str)]) {
        let want: Vec<_> = want
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect();
        assert_eq!(rows(v), want);
    }

    #[test]
    fn newest_first_without_jumping_the_queue() {
        let mut v = View::default();
        v.upsert_row(download(1, "downloading"));
        v.upsert_row(download(2, "queued"));
        v.upsert_row(download(3, "queued"));
        // O novo aparece em cima, mas espera a vez.
        expect(
            &v,
            &[("3", "2º na fila"), ("2", "1º na fila"), ("1", "Baixando")],
        );

        // "Baixar primeiro" muda a vez, não o lugar na lista.
        let mut first = download(3, "queued");
        first.position = 0;
        v.upsert_row(first);
        expect(
            &v,
            &[("3", "1º na fila"), ("2", "2º na fila"), ("1", "Baixando")],
        );

        // Quem sai da espera adianta os outros.
        v.upsert_row(download(3, "downloading"));
        expect(
            &v,
            &[("3", "Baixando"), ("2", "1º na fila"), ("1", "Baixando")],
        );
        v.upsert_row(download(4, "queued"));
        v.remove_row(2);
        expect(
            &v,
            &[("4", "1º na fila"), ("3", "Baixando"), ("1", "Baixando")],
        );

        // Outra fila tem a própria contagem; o filtro continua valendo.
        let mut other = download(5, "queued");
        other.queue_id = 2;
        v.upsert_row(other);
        v.filter = Some(1);
        v.rebuild();
        expect(
            &v,
            &[("4", "1º na fila"), ("3", "Baixando"), ("1", "Baixando")],
        );
        let mut moved = download(4, "queued");
        moved.queue_id = 2;
        v.upsert_row(moved);
        expect(&v, &[("3", "Baixando"), ("1", "Baixando")]);
    }

    #[test]
    fn search_keeps_up_with_changes() {
        let mut v = View::default();
        let named = |id, status, name: &str| {
            let mut d = download(id, status);
            d.file_name = name.into();
            d
        };
        v.upsert_row(named(1, "completed", "foto.jpg"));
        v.upsert_row(named(2, "queued", "filme.mkv"));
        v.upsert_row(named(3, "queued", "foto2.jpg"));
        v.set_search("foto", 0);
        // A vez na fila continua contando quem está escondido.
        expect(
            &v,
            &[("foto2.jpg", "2º na fila"), ("foto.jpg", "Concluído")],
        );

        // Novos e renomeados entram ou saem conforme o nome.
        v.upsert_row(named(4, "queued", "outro.zip"));
        v.upsert_row(named(5, "downloading", "a.bin"));
        v.upsert_row(named(5, "downloading", "foto3.jpg"));
        v.upsert_row(named(1, "completed", "x.jpg"));
        expect(
            &v,
            &[("foto3.jpg", "Baixando"), ("foto2.jpg", "2º na fila")],
        );

        // Escondido que sai da fila adianta os visíveis.
        v.remove_row(2);
        expect(
            &v,
            &[("foto3.jpg", "Baixando"), ("foto2.jpg", "1º na fila")],
        );

        // Vale junto com a fila escolhida; limpar a busca traz tudo de volta.
        v.filter = Some(2);
        v.rebuild();
        expect(&v, &[]);
        v.filter = None;
        v.set_search("", 0);
        assert_eq!(rows(&v).len(), 4);
    }

    #[test]
    fn form_roundtrip_and_validation() {
        let mut qs = vec![queue(1, "Principal"), queue(2, "Noite")];
        qs[1].on_finish = FinishAction::Hibernate;
        let f = form_of(&qs[1]);
        let c = config_of(&f, &qs).unwrap();
        assert_eq!(c.name, "Noite");
        assert_eq!(c.schedule, qs[1].schedule);
        assert_eq!(c.on_finish, FinishAction::Hibernate);

        let mut dup = new_form();
        dup.name = " noite ".into();
        assert!(config_of(&dup, &qs).unwrap_err().contains("já existe"));

        let mut empty = new_form();
        empty.name = "  ".into();
        assert!(config_of(&empty, &qs).is_err());

        let mut no_days = new_form();
        no_days.name = "Fim de semana".into();
        no_days.scheduled = true;
        no_days.days = ModelRc::new(VecModel::from(vec![false; 7]));
        assert!(config_of(&no_days, &qs).unwrap_err().contains("dia"));
        no_days.scheduled = false;
        assert!(
            config_of(&no_days, &qs).is_ok(),
            "sem horário, dias não importam"
        );
    }
}
