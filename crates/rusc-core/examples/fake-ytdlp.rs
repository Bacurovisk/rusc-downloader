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

/// Post de rede social com fotos servidas em `port`; como o de verdade, sai com
/// erro porque as fotos não têm vídeo.
fn post(url: &str, port: &str, dir: &Path) -> ! {
    let photo = |n: u8| format!("http://127.0.0.1:{port}/{n}.jpg");
    if url.contains("/status/") {
        let media = |n| format!(r#"{{"type": "photo", "media_url_https": "{}"}}"#, photo(n));
        let count = if url.contains("/status/1?") { 1 } else { 2 };
        let media: Vec<String> = (1..=count).map(media).collect();
        let page = format!(
            r#"{{"id_str": "{count}", "extended_entities": {{"media": [{}]}}}}"#,
            media.join(",")
        );
        std::fs::write("x.dump", page).unwrap();
    } else {
        let item = |id: &str, format: &str, n| {
            say(&format!(
                r#"RUSC-INFO {{"extractor_key": "Instagram", "id": "{id}", "playlist_id": "P",
                "channel": "ana.b", {format} "thumbnails": [{{"url": "http://127.0.0.1:{port}/x", "width": 9, "height": 9}},
                {{"url": "{}", "width": 90, "height": 90}}]}}"#,
                photo(n)
            )
            .replace('\n', ""));
        };
        item("a", "", 1);
        item("b", r#""format_id": "137","#, 9);
        progress("137", 500, 1000);
        if !url.contains("/falha") {
            let file = dir.join("b.mp4");
            std::fs::write(&file, b"video").unwrap();
            let file = serde_json::to_string(&file.to_string_lossy()).unwrap();
            say(&format!("RUSC-FILE {file}"));
        }
        item("c", "", 2);
    }
    eprintln!("ERROR: [x] No video formats found!");
    std::process::exit(1);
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
    if let Some((_, port)) = url.split_once("porta=") {
        post(&url, port, &dir);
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
