//! Troca de idioma. Fica num arquivo só dela porque o idioma vale para o
//! processo inteiro e atrapalharia os textos conferidos pelos outros testes.

use rusc_core::{Engine, Store, http};
use rusc_ipc::SettingsPatch;

#[tokio::test]
async fn language_is_applied_and_saved() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("rusc.db");
    let open = || {
        let store = Store::open(&db).unwrap();
        let client = http::build_client().unwrap();
        Engine::new(store, client, Engine::default_settings()).unwrap()
    };
    let engine = open();
    assert_eq!(engine.settings().language, "");
    let error = |e: &Engine| e.get(7).unwrap_err().to_string();
    assert_eq!(error(&engine), "download 7 não encontrado");

    let choose = |code: &str| {
        let patch = SettingsPatch {
            language: Some(code.into()),
            ..Default::default()
        };
        engine.set_settings(patch).unwrap();
    };
    choose("en");
    assert_eq!(error(&engine), "download 7 not found");
    assert_eq!(open().settings().language, "en");
    choose("pt-BR");
    assert_eq!(error(&engine), "download 7 não encontrado");
}
