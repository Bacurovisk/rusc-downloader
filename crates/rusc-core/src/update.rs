//! Atualização do próprio Rusc, a partir dos lançamentos no GitHub.
//!
//! O instalador baixado só é aberto se a assinatura dele (`.minisig`,
//! publicada junto) conferir com a chave pública embutida neste executável. O
//! SHA-256 não bastaria: quem conseguisse trocar o instalador no GitHub
//! trocaria a soma também. A chave privada fica só com quem publica.
//!
//! Isso vale para a cópia instalada pelo instalador. No zip e no Scoop, ou num
//! build sem a chave, o Rusc apenas avisa que há versão nova.

use anyhow::{Context, Result, anyhow, bail};
use minisign_verify::{PublicKey, Signature};
use reqwest::Client;
use rusc_i18n::t;
use std::path::{Path, PathBuf};
use tokio::process::{Child, Command};

use crate::tools;

/// Versão deste executável.
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// Criada por `installer\new-key.ps1`.
const PUBLIC_KEY: &str = include_str!("../update.pub");

/// Maior assinatura aceita (as reais têm uns 300 bytes).
const MAX_SIGNATURE: usize = 64 * 1024;

#[derive(Debug, Clone)]
pub struct Updater {
    /// Endereço do repositório.
    repo: String,
    key: Option<PublicKey>,
    /// Pasta temporária só da atualização.
    dir: PathBuf,
    /// Este executável foi posto aqui pelo instalador?
    installed: bool,
}

impl Updater {
    pub fn new(dir: PathBuf) -> Self {
        // O desinstalador do Inno Setup só existe ao lado da cópia instalada.
        let installed = cfg!(windows)
            && std::env::current_exe()
                .is_ok_and(|exe| exe.with_file_name("unins000.exe").is_file());
        Self::custom(
            env!("CARGO_PKG_REPOSITORY").to_owned(),
            PUBLIC_KEY,
            dir,
            installed,
        )
    }

    /// Com outro servidor e outra chave (testes).
    #[doc(hidden)]
    pub fn custom(repo: String, key: &str, dir: PathBuf, installed: bool) -> Self {
        Self {
            repo,
            key: PublicKey::decode(key).ok(),
            dir,
            installed,
        }
    }

    /// Dá para atualizar pela janela, ou só avisar?
    pub fn can_install(&self) -> bool {
        self.installed && self.key.is_some()
    }

    /// Versão mais nova publicada (rascunhos não contam).
    pub async fn latest(&self) -> Result<String> {
        let url = format!("{}/releases/latest/download/SHA256SUMS", self.repo);
        let version = tools::latest_release(&url).await?;
        // Ela vai virar nome de arquivo.
        if !version.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
            bail!(t!("versão inesperada no GitHub: {version}", version));
        }
        Ok(version)
    }

    /// Baixa o instalador da versão e confere a assinatura. `progress` recebe
    /// (bytes baixados, total ou 0).
    pub async fn download(
        &self,
        client: &Client,
        version: &str,
        mut progress: impl FnMut(u64, u64),
    ) -> Result<PathBuf> {
        let key = self
            .key
            .as_ref()
            .with_context(|| t!("este build não tem a chave"))?;
        let file = format!("rusc-downloader-{version}-setup-x64.exe");
        let url = format!("{}/releases/download/v{version}/{file}", self.repo);

        let signature = tools::fetch_text(client, &format!("{url}.minisig"), MAX_SIGNATURE)
            .await
            .with_context(|| t!("não foi possível obter a assinatura da versão nova"))?;
        let signature = Signature::decode(&signature).map_err(|_| bad_signature())?;
        // O nome é assinado junto: sem isto, um instalador antigo (de
        // assinatura válida) poderia ser oferecido como versão nova.
        let named = format!("file:{file}");
        if !signature.trusted_comment().split('\t').any(|f| f == named) {
            return Err(bad_signature());
        }
        let mut verifier = key.verify_stream(&signature).map_err(|_| bad_signature())?;

        self.clean_up();
        tokio::fs::create_dir_all(&self.dir)
            .await
            .with_context(|| t!("não foi possível criar {path}", path = self.dir.display()))?;
        let path = self.dir.join(file);
        let result = tools::fetch_file(client, &url, &path, &mut progress, |chunk| {
            verifier.update(chunk);
        })
        .await
        .and_then(|()| verifier.finalize().map_err(|_| bad_signature()));
        if result.is_err() {
            self.clean_up();
        }
        result.map(|()| path)
    }

    /// Abre o instalador, que encerra este núcleo, troca os arquivos e reabre o
    /// Rusc com a janela (veja `installer\rusc.iss`).
    pub fn launch(&self, setup: &Path) -> Result<Child> {
        Command::new(setup)
            .args([
                "/SILENT",
                "/SUPPRESSMSGBOXES",
                "/NORESTART",
                "/OPENWINDOW=1",
            ])
            .current_dir(&self.dir)
            .spawn()
            .with_context(|| t!("não foi possível abrir o instalador"))
    }

    /// Apaga o que sobrou da última atualização. O que estiver em uso fica
    /// para a próxima vez.
    pub fn clean_up(&self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn bad_signature() -> anyhow::Error {
    anyhow!(t!(
        "a assinatura do instalador não confere; nada foi instalado"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Só pode estar vazia (sem segunda linha) ou certa: com uma chave
    /// ilegível, o Rusc deixaria de se atualizar sem ninguém notar.
    #[test]
    fn embedded_key_is_readable() {
        if PUBLIC_KEY.trim().lines().count() > 1 {
            PublicKey::decode(PUBLIC_KEY).unwrap();
        }
    }
}
