# Code signing policy

*[Em português](#política-de-assinatura-de-código)*

**Status:** Rusc Downloader is applying to the [SignPath Foundation](https://signpath.org/) program. **Current releases
are not signed yet**, and approval is not guaranteed. Once the project is approved, the following applies to new releases:

> Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by
> [SignPath Foundation](https://signpath.org/).

**What will be signed.** Only the project's own files, built from this repository by
[GitHub Actions](../.github/workflows/release.yml): `rusc-core.exe`, `rusc-ui.exe`, `rusc-host.exe`, `rusc-plugin.exe` and
the installer. yt-dlp, ffmpeg and Deno are not part of the package: Rusc downloads them from their official pages only
when the user asks, and they are never signed by this project.

**Team roles**

- Committers and reviewers: [Bacurovisk](https://github.com/Bacurovisk)
- Approvers: [Bacurovisk](https://github.com/Bacurovisk)

Changes proposed by anyone else are reviewed before being merged, and every release will need manual approval before it is
signed.

**Privacy policy.** Rusc has no telemetry, account or ads, and sends no data to its developers. It connects to the sites
the user downloads from, to GitHub to look for new versions (the check for Rusc itself can be turned off in the settings)
and to the sites of the plugins the user turns on. See the full [privacy policy](../PRIVACY.md), with an English summary.

**Uninstalling.** Windows Settings → Apps → Rusc Downloader. It removes the program, its shortcuts and its browser
registration.

**Reporting a problem.** Use the [security policy](../SECURITY.md) for vulnerabilities or suspicious files.

## Política de assinatura de código

**Situação:** o Rusc Downloader está se inscrevendo no programa da [SignPath Foundation](https://signpath.org/). **Os
lançamentos atuais ainda não são assinados**, e a aprovação não é garantida. Se o projeto for aceito, os próximos
lançamentos terão assinatura gratuita fornecida pela [SignPath.io](https://about.signpath.io/), com certificado da
SignPath Foundation, que aparecerá como editor no Windows.

- **O que será assinado:** só os executáveis do projeto e o instalador, compilados deste repositório pelo GitHub Actions.
  O yt-dlp, o ffmpeg e o Deno não vêm no pacote e nunca são assinados por este projeto.
- **Papéis:** [Bacurovisk](https://github.com/Bacurovisk) escreve e revisa o código e aprova cada assinatura. Mudanças
  enviadas por outras pessoas são revisadas antes de entrar.
- **Privacidade:** veja a [política de privacidade](../PRIVACY.md).

Esta assinatura não é a mesma das [atualizações pela janela](guia.md#atualizações-do-rusc), que já existe e continua: aquela
é conferida pelo próprio Rusc; esta é a que o Windows confere.
