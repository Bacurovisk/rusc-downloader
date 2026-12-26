//! Idiomas do Rusc: todo texto que o usuário vê passa por [`t!`].
//!
//! O texto no código é o português; os outros idiomas são arquivos de texto,
//! uma frase por linha:
//!
//! ```text
//! # comentário
//! @code = en
//! @name = English
//! @decimal = .
//! Abrir janela = Open window
//! Erro ao abrir o arquivo: {e} = Could not open the file: {e}
//! ```
//!
//! À esquerda, o texto exatamente como no programa (`\n` = quebra de linha e
//! `\=` = sinal de igual); à direita, a tradução. O que está entre chaves é
//! preenchido pelo programa. Frase sem tradução aparece em inglês.
//!
//! Os idiomas de `lang/` vão dentro dos executáveis. O usuário pode criar o
//! dele, ou corrigir um destes, com um `.txt` na pasta [`user_dir`].
//!
//! O formato e a ideia vêm do BatteryHub, GPL-3.0-or-later:
//! <https://github.com/ferloom/Wireless-Device-Battery-Monitor>

use std::collections::HashMap;
use std::fmt::Display;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::RwLock;
use std::sync::atomic::{AtomicU32, Ordering};

/// Idioma do texto que está no código.
const SOURCE: &str = "pt-BR";
const SOURCE_NAME: &str = "Português (Brasil)";

/// Idioma de quem não tem o seu traduzido.
const FALLBACK: &str = "en";

/// Idiomas embutidos, além do português.
const BUILT_IN: &[(&str, &str)] = &[(FALLBACK, include_str!("../lang/en.txt"))];

/// Texto traduzido, com os `{campos}` preenchidos:
/// `t!("Sair")`, `t!("Erro: {e}", e)`, `t!("Fila {name}", name = q.name)`.
#[macro_export]
macro_rules! t {
    ($text:literal $(,)?) => {
        $crate::tr($text)
    };
    ($text:literal, $($name:ident $(= $value:expr)?),+ $(,)?) => {
        $crate::fill(&$crate::tr($text), &[$((stringify!($name), $crate::__value!($name $(= $value)?))),+])
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __value {
    ($name:ident) => {
        &$name as &dyn ::std::fmt::Display
    };
    ($name:ident = $value:expr) => {
        &$value as &dyn ::std::fmt::Display
    };
}

/// Marca um texto que fica guardado e só é traduzido depois, com [`tr`].
#[macro_export]
macro_rules! n_ {
    ($text:literal) => {
        $text
    };
}

/// Um arquivo de idioma lido.
#[derive(Debug, Default)]
struct Language {
    code: String,
    /// Nome no próprio idioma ("English").
    name: String,
    /// Separador decimal, se o arquivo disser qual é.
    decimal: Option<char>,
    texts: HashMap<String, String>,
}

/// Idioma em uso (`None` = o português do código).
struct Current {
    code: String,
    texts: HashMap<String, String>,
    decimal: char,
}

static CURRENT: RwLock<Option<Current>> = RwLock::new(None);
static GENERATION: AtomicU32 = AtomicU32::new(0);

fn with_current<T>(f: impl FnOnce(Option<&Current>) -> T) -> T {
    f(CURRENT.read().unwrap_or_else(|e| e.into_inner()).as_ref())
}

/// Tradução de um texto do código, ou ele mesmo se não houver.
pub fn tr(text: &str) -> String {
    with_current(|c| c.and_then(|c| c.texts.get(text)).cloned()).unwrap_or_else(|| text.to_owned())
}

/// Troca cada `{nome}` pelo valor. O que não estiver na lista fica como está.
pub fn fill(text: &str, values: &[(&str, &dyn Display)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let found = rest.find('}').and_then(|end| {
            let (_, value) = values.iter().find(|(name, _)| *name == &rest[1..end])?;
            Some((end, value))
        });
        match found {
            Some((end, value)) => {
                out.push_str(&value.to_string());
                rest = &rest[end + 1..];
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Número já formatado com ponto, no separador do idioma: "1.5" → "1,5".
pub fn decimal(number: &str) -> String {
    let separator = with_current(|c| c.map_or(',', |c| c.decimal));
    number.replacen('.', separator.encode_utf8(&mut [0; 4]), 1)
}

/// Muda a cada [`set_language`]: quem guarda textos prontos sabe que envelheceram.
pub fn generation() -> u32 {
    GENERATION.load(Ordering::Acquire)
}

/// Passa a usar um idioma de [`languages`] (vazio = o do Windows), relendo os
/// arquivos do usuário.
pub fn set_language(choice: &str) {
    let dir = user_dir();
    let code = if choice.is_empty() {
        let codes: Vec<String> = languages().into_iter().map(|(code, _)| code).collect();
        pick(&sys_locale::get_locale().unwrap_or_default(), &codes)
    } else {
        choice.to_owned()
    };
    let new = load(&code, dir.as_deref());
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = Some(new);
    GENERATION.fetch_add(1, Ordering::AcqRel);
}

/// Idiomas para escolher, em ordem alfabética: (código, nome).
pub fn languages() -> Vec<(String, String)> {
    languages_in(user_dir().as_deref())
}

fn languages_in(dir: Option<&Path>) -> Vec<(String, String)> {
    let mut list = vec![(SOURCE.to_owned(), SOURCE_NAME.to_owned())];
    list.extend(
        BUILT_IN
            .iter()
            .map(|(code, text)| ((*code).to_owned(), parse(text).name)),
    );
    for l in user_files(dir) {
        if !list
            .iter()
            .any(|(code, _)| code.eq_ignore_ascii_case(&l.code))
        {
            list.push((l.code, l.name));
        }
    }
    list.sort_by_key(|(_, name)| name.to_lowercase());
    list
}

/// Onde ficam os idiomas do usuário: `languages` na pasta de dados do Rusc.
fn user_dir() -> Option<PathBuf> {
    let data = match std::env::var_os("RUSC_DATA_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => dirs::data_local_dir()?.join("Rusc Downloader"),
    };
    Some(data.join("languages"))
}

/// O usuário criou ou corrigiu algum idioma?
pub fn has_user_files() -> bool {
    !user_files(user_dir().as_deref()).is_empty()
}

fn user_files(dir: Option<&Path>) -> Vec<Language> {
    let Some(Ok(entries)) = dir.map(fs::read_dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("txt")))
        .collect();
    paths.sort();
    let read = |p: &PathBuf| {
        let mut l = parse(&String::from_utf8_lossy(&fs::read(p).ok()?));
        if l.code.is_empty() {
            l.code = p.file_stem()?.to_string_lossy().into_owned();
        }
        if l.name.is_empty() {
            l.name = l.code.clone();
        }
        Some(l)
    };
    paths.iter().filter_map(read).collect()
}

/// Junta as camadas, da mais fraca para a mais forte: inglês, o idioma
/// embutido e os arquivos do usuário.
fn load(code: &str, dir: Option<&Path>) -> Current {
    let is_source = code.eq_ignore_ascii_case(SOURCE);
    let mut current = Current {
        code: code.to_owned(),
        texts: HashMap::new(),
        decimal: if is_source { ',' } else { '.' },
    };
    let mut add = |l: Language| {
        current.texts.extend(l.texts);
        current.decimal = l.decimal.unwrap_or(current.decimal);
    };
    for (built_in, text) in BUILT_IN {
        if built_in.eq_ignore_ascii_case(code) || (*built_in == FALLBACK && !is_source) {
            add(parse(text));
        }
    }
    for l in user_files(dir) {
        if l.code.eq_ignore_ascii_case(code) {
            add(l);
        }
    }
    current
}

/// O idioma mais próximo do de quem usa o PC: o mesmo, outro da mesma língua
/// (pt-PT → pt-BR) ou o inglês.
fn pick(system: &str, codes: &[String]) -> String {
    let language = |code: &str| {
        let end = code.find(['-', '_']).unwrap_or(code.len());
        code[..end].to_ascii_lowercase()
    };
    codes
        .iter()
        .find(|c| c.eq_ignore_ascii_case(system))
        .or_else(|| codes.iter().find(|c| language(c) == language(system)))
        .cloned()
        .unwrap_or_else(|| FALLBACK.to_owned())
}

fn parse(text: &str) -> Language {
    let mut l = Language::default();
    for line in text.trim_start_matches('\u{feff}').lines() {
        if line.trim_start().starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once(" = ") else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        match key {
            _ if value.is_empty() => {}
            "@code" => l.code = value.to_owned(),
            "@name" => l.name = value.to_owned(),
            "@decimal" => l.decimal = value.chars().next(),
            _ => {
                l.texts.insert(unescape(key), unescape(value));
            }
        }
    }
    l
}

fn unescape(text: &str) -> String {
    text.replace("\\n", "\n").replace("\\=", "=")
}

fn escape(text: &str) -> String {
    text.replace('\n', "\\n").replace('=', "\\=")
}

/// Cria um arquivo com todos os textos, para o usuário traduzir a partir do
/// idioma em uso, e devolve onde ele ficou. Não mexe nos que já existem.
pub fn create_template() -> io::Result<PathBuf> {
    let dir = user_dir().ok_or(io::ErrorKind::NotFound)?;
    fs::create_dir_all(&dir)?;
    let path = (1..)
        .map(|n| match n {
            1 => dir.join("my-language.txt"),
            n => dir.join(format!("my-language-{n}.txt")),
        })
        .find(|p| !p.exists())
        .ok_or(io::ErrorKind::AlreadyExists)?;
    fs::write(&path, template())?;
    Ok(path)
}

fn template() -> String {
    let notes = [
        t!("Traduza só o que vem depois do sinal de igual."),
        t!(
            "Não mude o que está entre chaves, como {name}, nem {newline} (quebra de linha).",
            newline = "\\n"
        ),
        t!(
            "Troque @code pelo código do idioma (ex.: es) e @name pelo nome dele, salve e escolha o idioma nas configurações do Rusc."
        ),
        t!(
            "Para corrigir um idioma que já existe, use o código dele e deixe só as linhas que mudam."
        ),
    ];
    let mut out: String = notes.iter().map(|n| format!("# {n}\n")).collect();
    let decimal = with_current(|c| c.map_or(',', |c| c.decimal));
    out.push_str(&format!(
        "\n@code = my-language\n@name = My language\n@decimal = {decimal}\n\n"
    ));
    // Na ordem do arquivo em inglês, que segue a do programa.
    let keys = BUILT_IN[0].1.lines().filter_map(|l| l.split_once(" = "));
    for (key, _) in keys.filter(|(k, _)| !k.starts_with(['#', '@'])) {
        out.push_str(&format!("{key} = {}\n", escape(&tr(&unescape(key)))));
    }
    // O Bloco de Notas antigo só quebra linha com \r\n.
    out.replace('\n', "\r\n")
}

/// Código do idioma em uso.
pub fn current() -> String {
    with_current(|c| c.map_or_else(|| SOURCE.to_owned(), |c| c.code.clone()))
}

#[cfg(test)]
mod tests;
