//! O executor de verdade, com o papel do núcleo feito aqui: respostas prontas
//! no lugar da rede. Cobre o isolamento e os plugins oficiais.

use rusc_ipc::plugin::{Call, Fetch, FetchReply, Hook, Message};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

fn run(
    code: &str,
    hook: Hook,
    arg: Value,
    settings: &[(&str, &str)],
    mut page: impl FnMut(Fetch) -> (u16, String),
) -> Result<Value, String> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_rusc-plugin"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut send = |line: String| writeln!(stdin, "{line}").unwrap();
    let settings: BTreeMap<_, _> = settings
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let call = Call {
        code: code.into(),
        hook,
        arg,
        settings,
    };
    send(serde_json::to_string(&call).unwrap());
    let mut result = Err("terminou sem responder".to_owned());
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        match serde_json::from_str(&line.unwrap()).unwrap() {
            Message::Fetch(f) => {
                let (status, body) = page(f);
                send(serde_json::to_string(&FetchReply::Ok { status, body }).unwrap());
            }
            Message::Log { .. } => {}
            Message::Done { value } => result = Ok(value),
            Message::Failed { message } => result = Err(message),
        }
    }
    child.wait().unwrap();
    result
}

fn eval(body: &str) -> Result<Value, String> {
    let code = format!("return {{ on_add = function(d) {body} end }}");
    run(
        &code,
        Hook::OnAdd,
        json!({"url": "https://a.com/", "x": null}),
        &[("k", "v")],
        |_| panic!("sem rede"),
    )
}

#[test]
fn plain_lua_works() {
    assert_eq!(
        eval("return { url = d.url .. rusc.settings.k }").unwrap(),
        json!({"url": "https://a.com/v"})
    );
    assert_eq!(eval("return nil").unwrap(), Value::Null);
    assert_eq!(eval("return d.x == nil").unwrap(), json!(true));
    assert_eq!(
        eval(r#"return rusc.json_encode(rusc.json_decode('{"a":[1,"é"]}'))"#).unwrap(),
        json!(r#"{"a":[1,"é"]}"#)
    );
    assert_eq!(eval("error('meu aviso', 0)").unwrap_err(), "meu aviso");
    assert!(
        eval("local x = nil; return x.y")
            .unwrap_err()
            .starts_with("main.lua:1:")
    );
}

#[test]
fn nothing_outside_the_sandbox() {
    for name in [
        "io",
        "package",
        "require",
        "loadfile",
        "dofile",
        "loadstring",
        "collectgarbage",
        "os.execute",
        "os.getenv",
        "os.remove",
        "os.exit",
        "debug",
    ] {
        assert_eq!(
            eval(&format!("return {name} == nil")).unwrap(),
            json!(true),
            "{name}"
        );
    }
    for write in [
        "string.format = nil",
        "rusc.get = nil",
        "rusc.settings.k = 'x'",
        "getmetatable('').__index = nil",
    ] {
        assert!(eval(write).is_err(), "{write}");
    }
}

#[test]
fn stops_runaway_code() {
    assert_eq!(
        eval("while true do pcall(function() while true do end end) end").unwrap_err(),
        "o plugin demorou demais"
    );
    assert!(
        eval("local t = {} while true do t[#t + 1] = string.rep('x', 100000) .. #t end")
            .unwrap_err()
            .contains("memória")
    );
}

const GITHUB: &str = include_str!("../../../plugins/github-latest/main.lua");

fn github(url: &str, status: u16, names: &[&str]) -> (Result<Value, String>, Vec<String>) {
    let mut asked = Vec::new();
    let assets: Vec<Value> = names
        .iter()
        .map(|n| json!({"name": n, "browser_download_url": format!("https://github.com/dl/{n}")}))
        .collect();
    let body = json!({ "assets": assets }).to_string();
    let r = run(GITHUB, Hook::OnAdd, json!({ "url": url }), &[], |f| {
        asked.push(f.url);
        (status, body.clone())
    });
    (r, asked)
}

#[test]
fn github_picks_the_windows_file() {
    let names = [
        "app-linux-x64.zip",
        "app-1.0-arm64-setup.exe",
        "app-1.0-x86-setup.exe",
        "app-1.0-win-x64.zip",
        "app-1.0-x64-setup.exe",
        "app-1.0-x64-setup.exe.sha256",
        "Source code.zip",
    ];
    for (url, api) in [
        ("https://github.com/a/b.c", "a/b.c/releases/latest"),
        ("https://www.github.com/a/b.git/", "a/b/releases/latest"),
        (
            "https://github.com/a/b/releases?page=1",
            "a/b/releases/latest",
        ),
        (
            "https://github.com/a/b/releases/tag/v1.0",
            "a/b/releases/tags/v1.0",
        ),
    ] {
        let (r, asked) = github(url, 200, &names);
        assert_eq!(r.unwrap()["file_name"], "app-1.0-x64-setup.exe", "{url}");
        assert_eq!(asked, [format!("https://api.github.com/repos/{api}")]);
    }
    let (r, _) = github(
        "https://github.com/a/b",
        200,
        &["tool-windows-amd64.zip", "tool.zip"],
    );
    assert_eq!(
        r.unwrap()["url"],
        "https://github.com/dl/tool-windows-amd64.zip"
    );
}

#[test]
fn github_leaves_other_links_alone() {
    for url in [
        "https://github.com/a/b/releases/download/v1/x.zip",
        "https://github.com/a/b/issues",
        "https://github.com/a",
        "https://gist.github.com/a/b",
    ] {
        let (r, asked) = github(url, 200, &[]);
        assert_eq!(r.unwrap(), Value::Null, "{url}");
        assert!(asked.is_empty(), "{url}");
    }
    assert!(github("https://github.com/a/b", 404, &[]).0.is_err());
    assert!(github("https://github.com/a/b", 200, &["x.deb"]).0.is_err());
}

#[test]
fn telegram_sends_the_name() {
    let code = include_str!("../../../plugins/telegram/main.lua");
    let done = json!({"name": "filme.mkv", "size": 1_610_612_736u64, "site": "a.com"});
    let mut sent = None;
    let config = [("token", "1:abc"), ("chat", "42")];
    run(code, Hook::OnFinish, done.clone(), &config, |f| {
        sent = Some(f);
        (200, "{}".into())
    })
    .unwrap();
    let f = sent.unwrap();
    assert_eq!(f.url, "https://api.telegram.org/bot1:abc/sendMessage");
    let body: Value = serde_json::from_str(&f.body.unwrap()).unwrap();
    assert_eq!(
        body,
        json!({"chat_id": "42", "text": "Download concluído: filme.mkv (1,5 GB)"})
    );
    let r = run(code, Hook::OnFinish, done.clone(), &[], |_| {
        panic!("sem rede")
    });
    assert!(r.unwrap_err().contains("preencha"));
    let r = run(code, Hook::OnFinish, done, &config, |_| {
        (401, String::new())
    });
    assert!(r.unwrap_err().contains("token"));
}
