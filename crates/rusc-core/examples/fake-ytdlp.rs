//! Imitação do yt-dlp para os testes (`tests/video.rs`): entende só os
//! argumentos que interessam e obedece ao endereço pedido.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn value(args: &[String], name: &str) -> Option<String> {
    let i = args.iter().position(|a| a == name)?;
    args.get(i + 1).cloned()
}

fn say(line: &str) {
    println!("{line}");
    let _ = std::io::stdout().flush();
}

fn progress(format: &str, done: u64, total: u64) {
    say(&format!(
        r#"RUSC-PROGRESS {{"format_id": "{format}", "downloaded_bytes": {done}, "total_bytes": {total}, "total_bytes_estimate": null, "speed": 1000.5}}"#
    ));
}

/// Neto do teste: dá sinal de vida num arquivo enquanto existir.
fn heartbeat(file: &Path) -> ! {
    loop {
        if let Ok(mut f) = std::fs::File::options()
            .create(true)
            .append(true)
            .open(file)
        {
            let _ = f.write_all(b".");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version") {
        println!("2026.01.02");
        return;
    }
    if let Some(file) = value(&args, "--heartbeat") {
        heartbeat(Path::new(&file));
    }
    let url = args.last().expect("endereço").clone();
    let dir = PathBuf::from(value(&args, "--paths").expect("--paths"));
    if url.contains("/erro") {
        eprintln!("WARNING: [generic] aviso");
        eprintln!("ERROR: Unsupported URL: {url}");
        std::process::exit(1);
    }
    if url.contains("/aovivo") {
        return;
    }
    say(r#"RUSC-INFO {"title": "V\u00eddeo: teste/1", "filesize_approx": 1200}"#);
    let part = dir.join("fake-1.part");
    if url.contains("/lento") && !part.exists() {
        std::fs::write(&part, b"metade").unwrap();
        progress("137", 500, 1000);
        // Outro processo, como o ffmpeg do yt-dlp de verdade.
        let me = std::env::current_exe().unwrap();
        let mut child = std::process::Command::new(me)
            .args(["--heartbeat", &value(&args, "--referer").unwrap()])
            .spawn()
            .unwrap();
        let _ = child.wait();
        return;
    }
    progress("137", 1000, 1000);
    progress("140", 200, 200);
    let ext = if args.iter().any(|a| a == "--extract-audio") {
        "mp3"
    } else {
        "mp4"
    };
    let file = dir.join(format!("fake-1.{ext}"));
    std::fs::write(&file, b"conteudo do video").unwrap();
    say(&format!(
        "RUSC-FILE {}",
        serde_json::to_string(&file.to_string_lossy()).unwrap()
    ));
    if args.iter().any(|a| a == "--max-downloads") {
        std::process::exit(101);
    }
}
