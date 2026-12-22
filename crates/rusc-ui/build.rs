fn main() {
    slint_build::compile("ui/main.slint").expect("falha ao compilar a interface Slint");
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
