use super::*;
use std::collections::BTreeSet;

const TEXT_START: [&str; 4] = ["t!(", "n_!(", "T.t(", "T.t1("];

/// O literal que começa em `text` (depois das aspas), como o Rust o leria.
fn literal(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return out,
            '\\' => match chars.next() {
                Some('n') => out.push('\n'),
                // Continuação de linha: o recuo da próxima não conta.
                Some('\n') => {
                    let rest = chars.as_str().trim_start();
                    chars = rest.chars();
                }
                Some(c) => out.push(c),
                None => {}
            },
            c => out.push(c),
        }
    }
    panic!("texto sem fim: {out}");
}

/// Todos os textos marcados para tradução num arquivo do projeto.
fn texts_in(source: &str, starts: &[&str]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for start in starts {
        for (i, _) in source.match_indices(start) {
            // `assert!(` também termina em `t!(`.
            if source[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                continue;
            }
            // O texto pode estar na linha de baixo.
            if let Some(text) = source[i + start.len()..].trim_start().strip_prefix('"') {
                out.insert(literal(text));
            }
        }
    }
    out
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            files(&path, out);
        } else {
            out.push(path);
        }
    }
}

/// Textos do núcleo, da janela, da ponte com o navegador e dos plugins oficiais.
fn program_texts() -> BTreeSet<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut paths = Vec::new();
    for dir in ["crates", "plugins"] {
        files(&root.join(dir), &mut paths);
    }
    let mut out = BTreeSet::new();
    for path in paths {
        let name = path.file_name().unwrap().to_string_lossy();
        let read = || fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
        if name == "tests.rs" {
            continue;
        } else if name == "lib.rs" && path.components().any(|c| c.as_os_str() == "rusc-i18n") {
            // Sem os exemplos dos comentários.
            let code: Vec<String> = read()
                .lines()
                .filter(|l| !l.trim_start().starts_with("//"))
                .map(str::to_owned)
                .collect();
            out.extend(texts_in(&code.join("\n"), &TEXT_START));
        } else if name.ends_with(".rs") || name.ends_with(".slint") {
            out.extend(texts_in(&read(), &TEXT_START));
        } else if name == "plugin.json" {
            // Traduzidos quando a janela mostra o plugin.
            let keys = ["\"name\": ", "\"description\": ", "\"label\": "];
            let read = read();
            for key in keys {
                for (i, _) in read.match_indices(key) {
                    out.insert(literal(&read[i + key.len() + 1..]));
                }
            }
        } else if name == "main.lua" {
            out.extend(texts_in(&read(), &["error("]));
        }
    }
    out
}

fn placeholders(text: &str) -> BTreeSet<&str> {
    text.split('{')
        .skip(1)
        .filter_map(|p| p.split_once('}').map(|(name, _)| name))
        .collect()
}

#[test]
fn every_language_is_complete() {
    let program = program_texts();
    assert!(program.contains("Abrir janela") && program.contains("Conectando ao núcleo..."));
    for (code, file) in BUILT_IN {
        let l = parse(file);
        assert_eq!(l.code, *code);
        assert!(!l.name.is_empty() && l.decimal.is_some());
        let translated: BTreeSet<String> = l.texts.keys().cloned().collect();
        let list = |set: Vec<&String>| -> String {
            set.iter().map(|t| format!("{} = \n", escape(t))).collect()
        };
        let missing = list(program.difference(&translated).collect());
        assert!(
            missing.is_empty(),
            "acrescente a lang/{code}.txt:\n{missing}"
        );
        let unused = list(translated.difference(&program).collect());
        assert!(unused.is_empty(), "sobrando em lang/{code}.txt:\n{unused}");
        for (text, translation) in &l.texts {
            assert_eq!(placeholders(text), placeholders(translation), "{text}");
            assert_eq!(
                text.matches('\n').count(),
                translation.matches('\n').count(),
                "{text}"
            );
        }
    }
}

#[test]
fn file_format() {
    let l = parse(
        "\u{feff}# nota\r\n@code = xx\r\n@name = Teste\r\n@decimal = ,\r\n\
         Sair = Exit\r\nVazio = \r\nA\\nB = C\\nD\r\n0 \\= sem = 0 \\= none\r\nsem tradução\r\n",
    );
    assert_eq!((l.code.as_str(), l.name.as_str()), ("xx", "Teste"));
    assert_eq!(l.decimal, Some(','));
    assert_eq!(l.texts.len(), 3);
    assert_eq!(l.texts["Sair"], "Exit");
    assert_eq!(l.texts["A\nB"], "C\nD");
    assert_eq!(l.texts["0 = sem"], "0 = none");
}

#[test]
fn placeholders_are_filled_once() {
    let name = "{e}";
    assert_eq!(t!("{name}: {e} {x}", name, e = 40 + 2), "{e}: 42 {x}");
    assert_eq!(fill("a { b", &[]), "a { b");
    assert_eq!(fill("{a}{a}", &[("a", &1)]), "11");
}

#[test]
fn system_language() {
    let codes = ["en", "pt-BR", "es"].map(str::to_owned);
    for (system, expected) in [
        ("pt-BR", "pt-BR"),
        ("pt-PT", "pt-BR"),
        ("en-GB", "en"),
        ("es-MX", "es"),
        ("de-DE", "en"),
        ("", "en"),
    ] {
        assert_eq!(pick(system, &codes), expected, "{system}");
    }
}

#[test]
fn user_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = Some(dir.path());
    let write = |name: &str, text: &str| fs::write(dir.path().join(name), text).unwrap();
    write("es.txt", "@name = Español\n@decimal = ,\nSair = Salir\n");
    write("fix.txt", "@code = en\nSair = Quit now\n");
    write("fix-pt.txt", "@code = pt-BR\nSair = Encerrar\n");

    let list = languages_in(path);
    let names: Vec<&str> = list.iter().map(|(_, name)| name.as_str()).collect();
    assert_eq!(names, ["English", "Español", "Português (Brasil)"]);

    let es = load("es", path);
    assert_eq!((es.texts["Sair"].as_str(), es.decimal), ("Salir", ','));
    // O que falta aparece em inglês.
    assert_eq!(es.texts["Abrir janela"], "Open window");
    assert_eq!(load("en", path).texts["Sair"], "Quit now");
    let pt = load("pt-BR", path);
    assert_eq!((pt.texts.len(), pt.decimal), (1, ','));
}

#[test]
fn template_lists_every_text() {
    let l = parse(&super::template());
    assert_eq!(l.texts.len(), parse(BUILT_IN[0].1).texts.len());
    // Sem escolher idioma, parte do português.
    assert_eq!(l.texts["Abrir janela"], "Abrir janela");
}
