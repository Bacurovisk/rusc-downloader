//! `rusc-host.exe`: host de native messaging do Rusc Downloader.
//!
//! O navegador inicia este programa quando a extensão manda uma mensagem.
//! Ele repassa os pedidos ao núcleo pelo named pipe (iniciando o
//! `rusc-core.exe` da mesma pasta se ele não estiver rodando) e devolve as
//! respostas. Nada de hooks, injeção de DLL ou serviço residente.
//!
//! Uso manual:
//! * `rusc-host --install [--extension-id ID ...]` registra o host para
//!   Chrome, Edge, Chromium e Firefox (só `HKCU`, sem administrador);
//! * `rusc-host --uninstall` desfaz o registro.
//!
//! Qualquer outra forma de chamada (o Chrome passa a origem da extensão e
//! `--parent-window=...`; o Firefox, o caminho do manifesto e o ID) entra no
//! modo ponte via stdin/stdout.

mod bridge;
mod register;

use std::io;
use std::process::ExitCode;
use std::time::Duration;

/// Quanto esperar o núcleo recém-iniciado abrir o pipe.
const CORE_STARTUP: Duration = Duration::from_secs(8);

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("--install") => register::install(&extension_ids(&args[1..])),
        Some("--uninstall") => register::uninstall(),
        Some("--help" | "-h") => {
            println!(
                "rusc-host {}\n\n  --install [--extension-id ID ...]  registra o host no Chrome, Edge, Chromium e Firefox\n  --uninstall                         remove o registro",
                env!("CARGO_PKG_VERSION")
            );
            Ok(())
        }
        _ => run_bridge(),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            // stderr vai para o log do navegador; stdout é do protocolo.
            eprintln!("rusc-host: {e:#}");
            ExitCode::FAILURE
        }
    }
}

/// IDs extras passados com `--extension-id ID`.
fn extension_ids(args: &[String]) -> Vec<String> {
    let mut ids = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--extension-id" {
            if let Some(id) = it.next() {
                ids.push(id.trim().to_owned());
            }
        } else if let Some(id) = a.strip_prefix("--extension-id=") {
            ids.push(id.trim().to_owned());
        }
    }
    ids
}

fn run_bridge() -> anyhow::Result<()> {
    rusc_i18n::set_language("");
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let result = rt.block_on(bridge::run(
        tokio::io::stdin(),
        tokio::io::stdout(),
        connect_or_launch,
    ));
    // A leitura do stdin roda numa thread bloqueante; não esperar por ela.
    rt.shutdown_background();
    Ok(result?)
}

/// Conecta ao núcleo; se ele não estiver rodando, inicia e espera o pipe.
async fn connect_or_launch() -> io::Result<rusc_ipc::transport::ClientStream> {
    if let Ok(s) = rusc_ipc::transport::connect().await {
        return Ok(s);
    }
    spawn_core()?;
    let deadline = tokio::time::Instant::now() + CORE_STARTUP;
    loop {
        tokio::time::sleep(Duration::from_millis(150)).await;
        match rusc_ipc::transport::connect().await {
            Ok(s) => return Ok(s),
            Err(e) if tokio::time::Instant::now() >= deadline => return Err(e),
            Err(_) => {}
        }
    }
}

/// Inicia `rusc-core` (mesma pasta) totalmente desligado do navegador.
fn spawn_core() -> io::Result<()> {
    let exe = std::env::current_exe()?;
    let core = exe.with_file_name(if cfg!(windows) {
        "rusc-core.exe"
    } else {
        "rusc-core"
    });
    let mut cmd = std::process::Command::new(core);
    cmd.arg(rusc_ipc::app::TRAY_ONLY);
    // Essencial: o stdin/stdout deste processo são o canal do navegador.
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        // O navegador põe o host num "job" que mata os filhos quando ele
        // termina; o núcleo precisa sobreviver ao host.
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        cmd.creation_flags(CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB);
        if cmd.spawn().is_ok() {
            return Ok(());
        }
        // O job não permite sair dele: inicia mesmo assim.
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn().map(|_| ())
}
