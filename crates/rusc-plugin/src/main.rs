//! `rusc-plugin.exe`: roda uma função de um plugin e termina.
//!
//! O núcleo inicia um processo destes por chamada e o encerra se demorar. O
//! código roda no Luau em modo isolado, sem arquivos, sem programas e com
//! limite de memória; a rede é pedida ao núcleo (ver [`rusc_ipc::plugin`]).

// O núcleo traduz os erros antes de mostrar.
use mlua::chunk::ChunkMode;
use mlua::serde::SerializeOptions;
use mlua::{Error, Function, Lua, LuaOptions, LuaSerdeExt, Result, StdLib, Table, Value, VmState};
use rusc_i18n::n_;
use rusc_ipc::plugin::{Call, Fetch, FetchReply, Message};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::io::{self, BufRead, Write};
use std::process::ExitCode;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Memória que o plugin pode usar.
const MAX_MEMORY: usize = 32 * 1024 * 1024;
/// Tempo de processamento, sem contar a espera pela rede.
const MAX_BUSY: Duration = Duration::from_secs(5);

fn main() -> ExitCode {
    let call: Call = match read() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("rusc-plugin é iniciado pelo Rusc Downloader: {e}");
            return ExitCode::FAILURE;
        }
    };
    let last = match run(call) {
        Ok(value) => Message::Done { value },
        Err(e) => Message::Failed { message: brief(&e) },
    };
    match send(&last) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

fn read<T: serde::de::DeserializeOwned>() -> io::Result<T> {
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line)?;
    Ok(serde_json::from_str(&line)?)
}

fn send(m: &Message) -> io::Result<()> {
    let mut out = io::stdout().lock();
    serde_json::to_writer(&mut out, m)?;
    out.write_all(b"\n")?;
    out.flush()
}

/// `null` do JSON vira `nil`.
const TO_LUA: SerializeOptions = SerializeOptions::new()
    .serialize_none_to_null(false)
    .serialize_unit_to_null(false);

fn run(call: Call) -> Result<serde_json::Value> {
    let libs = StdLib::MATH
        | StdLib::STRING
        | StdLib::TABLE
        | StdLib::UTF8
        | StdLib::BIT
        | StdLib::BUFFER
        | StdLib::COROUTINE
        | StdLib::OS;
    let lua = Lua::new_with(libs, LuaOptions::default())?;
    lua.set_memory_limit(MAX_MEMORY)?;
    let deadline = Rc::new(Cell::new(Instant::now() + MAX_BUSY));
    lua.globals().set("rusc", api(&lua, &call, &deadline)?)?;
    for name in ["require", "loadstring", "collectgarbage"] {
        lua.globals().set(name, Value::Nil)?;
    }
    // Daqui em diante as bibliotecas e o `rusc` são só de leitura.
    lua.sandbox(true)?;
    lua.set_interrupt(move |_| {
        if Instant::now() > deadline.get() {
            Err(Error::runtime("o plugin demorou demais"))
        } else {
            Ok(VmState::Continue)
        }
    });
    let plugin: Table = lua
        .load(call.code)
        .set_name("=main.lua")
        .set_mode(ChunkMode::Text)
        .eval()?;
    let hook: Function = plugin.get(call.hook.as_str())?;
    let arg = lua.to_value_with(&call.arg, TO_LUA)?;
    let value: Value = hook.call(arg)?;
    lua.from_value(value)
}

/// Tabela `rusc`, tudo o que o plugin tem além do Lua puro.
fn api(lua: &Lua, call: &Call, deadline: &Rc<Cell<Instant>>) -> Result<Table> {
    let rusc = lua.create_table()?;
    let settings = lua.create_table()?;
    for (key, value) in &call.settings {
        settings.set(key.as_str(), value.as_str())?;
    }
    settings.set_readonly(true);
    rusc.set("settings", settings)?;

    let clock = deadline.clone();
    let get = move |lua: &Lua, (url, headers): (String, Option<BTreeMap<String, String>>)| {
        fetch(lua, &clock, url, None, headers)
    };
    rusc.set("get", lua.create_function(get)?)?;
    let clock = deadline.clone();
    type Post = (String, String, Option<BTreeMap<String, String>>);
    let post =
        move |lua: &Lua, (url, body, headers): Post| fetch(lua, &clock, url, Some(body), headers);
    rusc.set("post", lua.create_function(post)?)?;

    let decode = |lua: &Lua, text: String| {
        let value: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| Error::runtime(format!("JSON inválido: {e}")))?;
        lua.to_value_with(&value, TO_LUA)
    };
    rusc.set("json_decode", lua.create_function(decode)?)?;
    let encode = |lua: &Lua, value: Value| {
        let value: serde_json::Value = lua.from_value(value)?;
        Ok(value.to_string())
    };
    rusc.set("json_encode", lua.create_function(encode)?)?;
    let log = |_: &Lua, text: String| send(&Message::Log { text }).map_err(Error::external);
    rusc.set("log", lua.create_function(log)?)?;
    rusc.set_readonly(true);
    Ok(rusc)
}

/// Pede uma página ao núcleo. A espera não conta como tempo do plugin.
fn fetch(
    lua: &Lua,
    deadline: &Cell<Instant>,
    url: String,
    body: Option<String>,
    headers: Option<BTreeMap<String, String>>,
) -> Result<Table> {
    let start = Instant::now();
    let request = Fetch {
        url,
        headers: headers.unwrap_or_default(),
        body,
    };
    send(&Message::Fetch(request)).map_err(Error::external)?;
    let reply: FetchReply = read().map_err(Error::external)?;
    deadline.set(deadline.get() + start.elapsed());
    match reply {
        FetchReply::Ok { status, body } => {
            let page = lua.create_table()?;
            page.set("status", status)?;
            page.set("body", body)?;
            Ok(page)
        }
        FetchReply::Error { message } => Err(Error::runtime(message)),
    }
}

/// Erro em uma linha, sem a pilha de chamadas.
fn brief(e: &Error) -> String {
    let text = match e {
        Error::MemoryError(_) => n_!("o plugin usou memória demais").to_owned(),
        Error::CallbackError { cause, .. } => return brief(cause),
        e => e.to_string(),
    };
    let line = text.lines().next().unwrap_or_default();
    let line = line.strip_prefix("runtime error: ").unwrap_or(line);
    line.chars().take(300).collect()
}
