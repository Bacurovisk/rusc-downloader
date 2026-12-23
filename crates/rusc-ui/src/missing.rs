//! Descobre quais downloads concluídos não têm mais o arquivo na pasta, para
//! a lista mostrá-los riscados. Só olha o disco: não apaga nem grava nada.

use crate::{MainWindow, VIEW};
use rusc_ipc::DownloadId;
use slint::{ComponentHandle, Weak};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Intervalo entre as verificações.
const INTERVAL: Duration = Duration::from_secs(2);

/// Em disco lento, a pausa é pelo menos este múltiplo do tempo gasto.
const REST: u32 = 20;

thread_local! {
    static TIMER: slint::Timer = slint::Timer::default();
    /// Há uma verificação em andamento; ao terminar, ela marca a próxima.
    static BUSY: Cell<bool> = const { Cell::new(false) };
}

/// Verifica agora (a lista acabou de chegar) e depois continua sozinho.
pub fn check_now(w: &MainWindow) {
    schedule(w.as_weak(), Duration::ZERO);
}

fn schedule(weak: Weak<MainWindow>, delay: Duration) {
    TIMER.with(|t| {
        t.start(slint::TimerMode::SingleShot, delay, move || check(&weak));
    });
}

fn check(weak: &Weak<MainWindow>) {
    let Some(w) = weak.upgrade() else { return };
    if BUSY.get() {
        return;
    }
    // Minimizada, ninguém vê: deixa o disco dormir.
    if is_minimized(&w) {
        schedule(weak.clone(), INTERVAL);
        return;
    }
    let files = VIEW.with_borrow(|v| v.completed_files());
    BUSY.set(true);
    let weak = weak.clone();
    // Fora da thread da interface: uma pasta de rede pode demorar a responder.
    std::thread::spawn(move || {
        let start = Instant::now();
        let missing = find(&files);
        let rest = INTERVAL.max(start.elapsed() * REST);
        let _ = slint::invoke_from_event_loop(move || {
            BUSY.set(false);
            VIEW.with_borrow_mut(|v| v.set_missing(missing));
            schedule(weak, rest);
        });
    });
}

fn is_minimized(w: &MainWindow) -> bool {
    use slint::winit_030::WinitWindowAccessor;
    w.window()
        .with_winit_window(|win| win.is_minimized())
        .flatten()
        .unwrap_or(false)
}

/// Quais destes arquivos sumiram. `files` vem do download mais novo para o
/// mais antigo: se dois têm o mesmo caminho, o arquivo que está lá é do mais
/// novo, porque o Rusc só repete um nome depois que o anterior saiu da pasta.
fn find(files: &[(DownloadId, PathBuf)]) -> HashSet<DownloadId> {
    let mut drives: HashMap<&Path, bool> = HashMap::new();
    let mut seen: HashSet<&Path> = HashSet::new();
    files
        .iter()
        .filter(|(_, path)| {
            // Pendrive fora ou rede caída não é arquivo apagado.
            let drive = path.ancestors().last().unwrap_or(path);
            let online = *drives
                .entry(drive)
                .or_insert_with(|| std::fs::metadata(drive).is_ok());
            online && (!seen.insert(path) || is_gone(path))
        })
        .map(|(id, _)| *id)
        .collect()
}

/// Na dúvida (sem permissão, disco com erro), o arquivo continua valendo.
fn is_gone(path: &Path) -> bool {
    matches!(std::fs::symlink_metadata(path), Err(e) if e.kind() == ErrorKind::NotFound)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_deleted_files() {
        let dir = std::env::temp_dir().join(format!("rusc-missing-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let here = dir.join("a.zip");
        std::fs::write(&here, b"x").unwrap();
        let files = [
            (5, here.clone()),
            (4, dir.join("apagado.zip")),
            (3, dir.join("pasta apagada").join("b.zip")),
            // Baixado de novo com o mesmo nome: o arquivo é do 5.
            (2, here.clone()),
            // Sem unidade conhecida: não dá para saber.
            (1, PathBuf::from("sem-unidade/c.zip")),
        ];
        assert_eq!(find(&files), HashSet::from([4, 3, 2]));
        std::fs::remove_file(&here).unwrap();
        assert_eq!(find(&files), HashSet::from([5, 4, 3, 2]));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn unplugged_drive_is_not_deleted() {
        let free = (b'D'..=b'Z')
            .map(|c| format!("{}:\\", c as char))
            .find(|d| std::fs::metadata(d).is_err());
        if let Some(drive) = free {
            let files = [(1, Path::new(&drive).join("a.zip"))];
            assert!(find(&files).is_empty());
        }
    }
}
