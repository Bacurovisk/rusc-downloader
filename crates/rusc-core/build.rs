//! Ajuste de link no Windows (MSVC).
//!
//! O `aws-lc-sys` (criptografia do rustls) marca alguns símbolos com
//! `__declspec(dllexport)`. Por isso o linker do MSVC trata o `rusc-core.exe`
//! como se exportasse funções e gera `rusc_core.lib`/`rusc_core.exp` ao lado,
//! imprimindo "Criando biblioteca ...". O rustc repassa isso como o aviso
//! `linker_messages`, que vira erro no CI (`-D warnings`).
//!
//! Um .exe não precisa de biblioteca de importação, então pedimos ao linker
//! para não gerá-la. Usamos `cargo:rustc-link-arg-bins` (e não
//! `.cargo/config.toml`) porque a variável `RUSTFLAGS` do CI substituiria a config.

fn main() {
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env == "msvc" {
        println!("cargo:rustc-link-arg-bins=/NOIMPLIB");
        println!("cargo:rustc-link-arg-bins=/NOEXP");
    }
    println!("cargo:rerun-if-changed=build.rs");
    windows_resources();
}

/// Ícone e dados de versão do executável. Na checagem cruzada para MSVC (sem o
/// compilador de recursos do Windows SDK) não há o que gerar.
fn windows_resources() {
    let target = |name: &str| std::env::var(format!("CARGO_CFG_TARGET_{name}")).unwrap_or_default();
    if target("OS") != "windows" || (cfg!(not(windows)) && target("ENV") == "msvc") {
        return;
    }
    println!("cargo:rerun-if-changed=../../assets/rusc.ico");
    winresource::WindowsResource::new()
        .set_icon("../../assets/rusc.ico")
        .compile()
        .expect("falha ao gerar os recursos do executável");
}
