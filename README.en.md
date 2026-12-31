<p align="right"><a href="README.md">Português</a> · <b>English</b></p>

<p align="center"><img src="docs/imagens/icone.png" width="104" alt="Rusc Downloader icon"></p>

<h1 align="center">Rusc Downloader</h1>

<p align="center">
<b>A lightweight, straightforward and completely free download manager for Windows.</b><br>
Files, videos and social media photos in a single list, with queues, schedules and reliable resume.<br>
<sub>Open source, written in Rust. In English and Portuguese. No ads, no account, no telemetry.</sub>
</p>

<p align="center">
<a href="../../releases/latest"><img src="https://img.shields.io/github/v/release/Bacurovisk/rusc-downloader?label=version&color=2ea44f" alt="Latest version"></a>
<a href="../../releases"><img src="https://img.shields.io/github/downloads/Bacurovisk/rusc-downloader/total?label=downloads&logo=github" alt="Total downloads"></a>
<a href="../../actions/workflows/ci.yml"><img src="../../actions/workflows/ci.yml/badge.svg" alt="CI status"></a>
<img src="https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-0078d4" alt="Windows 10 and 11, 64-bit">
<img src="https://img.shields.io/badge/made%20with-Rust-dea584?logo=rust" alt="Made with Rust">
<a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-blue" alt="GPL-3.0 license"></a>
</p>

<h3 align="center">
<a href="../../releases/latest">⬇ Download</a> &nbsp;·&nbsp;
<a href="#browser-extension">🧩 Browser extension</a> &nbsp;·&nbsp;
<a href="#common-questions">❓ Common questions</a> &nbsp;·&nbsp;
<a href="../../issues/new/choose">💬 Issues and ideas</a>
</h3>

<p align="center">
<a href="https://apps.microsoft.com/detail/9n62127cbkcx?referrer=appbadge&mode=full"><img src="https://get.microsoft.com/images/en-us%20light.svg" width="200" alt="Rusc Downloader in the Microsoft Store, for Windows 11"></a>
</p>

<p align="center">
<img src="assets/loja/microsoft-en/janela.png" width="820" alt="The Rusc window with its list of downloads">
</p>

<details>
<summary><b>More screenshots: search, queues, rules and extension</b></summary>
<p align="center">
<br><b>Search by name, site or date</b><br>
<img src="assets/loja/microsoft-en/busca.png" width="720" alt="The search box open, with the list filtered by what was typed"><br><br>
<b>Queue with a schedule, days of the week and an action when it finishes</b><br>
<img src="assets/loja/microsoft-en/fila.png" width="720" alt="Queue editing panel"><br><br>
<b>Automatic rules</b><br>
<img src="assets/loja/microsoft-en/regras.png" width="720" alt="List of rules: the file type and the site choose the subfolder and the queue"><br><br>
<b>Extension capture rules</b><br>
<img src="assets/loja/regras-en.png" width="720" alt="Rules page of the browser extension">
</p>
</details>

> [!NOTE]
> The app and the extension are in English. The detailed guides in [`docs/`](docs) are only in Portuguese for now, and links to them are marked **(pt)**. Issues are welcome in English.

## Download and install

Get **`rusc-downloader-<version>-setup-x64.exe`** from the [**latest release**](../../releases/latest) and run it. It
works on 64-bit Windows 10 (1809 or later) and Windows 11, without administrator rights and with nothing to install first.

> [!NOTE]
> The executables are **not code-signed yet**, so SmartScreen may say "Windows protected your PC" the first time. Click
> **More info** and then **Run anyway**. You can [check the file](#check-the-file) first if you like.
> On Windows 11, the [Microsoft Store](https://apps.microsoft.com/detail/9N62127CBKCX) edition is signed by the Store and does not show this warning.

**Other ways to install**

| Option | How |
|---|---|
| Microsoft Store | [Rusc Downloader in the Store](https://apps.microsoft.com/detail/9N62127CBKCX), for Windows 11. The Store keeps it updated, and it has [a few differences](#microsoft-store-edition) |
| Scoop | `scoop install https://github.com/Bacurovisk/rusc-downloader/releases/latest/download/rusc-downloader.json` |
| Portable | Extract `rusc-downloader-<version>-x64.zip` to a folder and run `rusc-core.exe --open` |
| winget | `winget install Bacurovisk.RuscDownloader`, once Microsoft accepts the package (under review) |

<a id="microsoft-store-edition"></a>
<details>
<summary><b>How the Microsoft Store edition differs</b></summary>

- **Updates** come from the Store. Its version number has 1 added to the first digit: 0.7.0 shows up there as 1.7.0.
- **Browser capture has to be connected**, once per browser: click the extension icon, then
  **Using Rusc from the Microsoft Store? Connect…**, let the browser open Rusc and answer **Yes**.
- **Rusc has to be running** to capture downloads, even if only in the tray. If it is closed, the browser downloads as usual.
- **Use only one edition.** The Store edition starts with an empty list and does not run alongside the installer one.

</details>

<details>
<summary><b>What the installer does, how to update and how to uninstall</b></summary>

- **Installing** copies the program to `%LOCALAPPDATA%\Programs\Rusc Downloader`, creates the Start menu shortcut (and a
  desktop one, if you tick it) and registers browser capture. All of it only for your user.
- **Updating** happens in the Rusc window, or by installing over the current version, even with Rusc open: it saves the
  progress, closes, is replaced and comes back. Your list, queues and settings are kept.
- **Uninstalling** (Windows Settings → Apps) removes the program, its shortcuts, the start with Windows and the browser
  registration, and asks whether to also delete the list, settings, plugins, languages you created and video components.
  The files you downloaded are never deleted.

</details>

<a id="check-the-file"></a>
<details>
<summary><b>Check the file before opening it</b></summary>

Compare the result of this command with the `SHA256SUMS` file of the release:

```powershell
Get-FileHash file.exe
```

Or use the [GitHub CLI](https://cli.github.com/) to confirm that it was built from the code in this repository:

```powershell
gh attestation verify file.exe -R Bacurovisk/rusc-downloader
```

</details>

## Browser extension

It sends your browser downloads straight to Rusc. Install the program first, then the extension:

| Browser | Where to get it |
|---|---|
| **Chrome** and **Brave** | [Chrome Web Store](https://chromewebstore.google.com/detail/rusc-downloader/nolnkpgjmjgjnlchkjglelpeffgcedak) |
| **Edge** | [Edge Add-ons](https://microsoftedge.microsoft.com/addons/detail/lpmcfpcfpfgjfpclnpebcanplohmamfk) |
| **Firefox** | [Firefox Add-ons](https://addons.mozilla.org/addon/rusc-downloader/) |

Click the extension icon: it should say **Connected to Rusc**. You choose the minimum size, the file types and the sites
it captures. To leave a download to the browser, hold **Alt** while clicking the link (**Ctrl** in Firefox). If Rusc does
not answer, the browser downloads the file as usual. [More about the extension (pt)](docs/extensao.md).

## Features

<table>
<tr>
<td width="50%" valign="top"><b>⚡ Fast and crash-proof</b><br>Up to 32 connections per file. Lost your internet or power? The download continues where it stopped.</td>
<td width="50%" valign="top"><b>🎬 Videos and social media</b><br>Videos from YouTube and many other sites, audio only as MP3, and photos from public Instagram, Facebook, X, TikTok and Pinterest posts.</td>
</tr>
<tr>
<td valign="top"><b>🗓 Scheduled queues</b><br>Download overnight, limit how many run at once, and let the PC sleep, hibernate or shut down at the end.</td>
<td valign="top"><b>🗂 Everything in its place</b><br>Rules send each file type or site to the subfolder and queue you chose. Search finds old downloads.</td>
</tr>
<tr>
<td valign="top"><b>🧩 Capture without tricks</b><br>Extensions for Chrome, Edge, Brave and Firefox, and an offer to download the links you copy.</td>
<td valign="top"><b>🛡 On the side of security</b><br>Files marked as coming from the internet, optional scanning with Defender, and updates with a verified signature.</td>
</tr>
</table>

**In detail:**

<details>
<summary><b>Downloads</b></summary>

- **Several connections per file** (up to 32), over HTTP and HTTPS.
- **Resume** after a pause, a network drop, closing the program or the PC shutting down. Progress is only saved after the
  data is on disk, in a crash-safe database (SQLite in WAL mode).
- **Direct writing** to a file already reserved at its final size: there is no step to join the parts at the end.
- **Update link**: did the address expire? Paste the new one and continue the same download.
- **Speed limit**, and a limit on how many downloads run at once.
- [How a download works inside (pt)](docs/desenvolvimento.md#como-um-download-funciona)

</details>

<details>
<summary><b>Videos, music and photos</b></summary>

- **Paste the page link** and click **Add**: the video joins the queue like any other download.
- **Quality** comes from the settings (up to 1080p by default) or is chosen on the spot: best, 1080p, 720p, 480p or audio
  only, as MP3.
- **Photos and videos from public posts** on Instagram, Facebook, X, TikTok and Pinterest. A post with several items
  becomes a folder.
- [yt-dlp](https://github.com/yt-dlp/yt-dlp) does the work, with ffmpeg and Deno. If they are missing, Rusc offers to
  download them from their official pages with one click, and tells you when yt-dlp or Deno has a new version.
- It does not download whole playlists, live streams or content that needs a login yet. Respect the rights of the people
  who published it and the rules of each site.

</details>

<details>
<summary><b>Queues, schedules and rules</b></summary>

- **Several queues**, each with its own limit of simultaneous downloads, and an optional overall limit.
- **A schedule** per queue: start and end time, days of the week, and **Start now** when you do not want to wait.
- **Change the order** of waiting downloads, or move them to another queue, with a right-click.
- **When it finishes**: sleep, hibernate or shut down the PC, with 1 minute to cancel.
- **Automatic rules**: the file type and the site choose the subfolder and the queue.

</details>

<details>
<summary><b>Window, tray, clipboard and languages</b></summary>

- **The window only exists when you need it.** Close it and the downloads continue from the icon near the clock, which can
  also pause or resume everything and start with Windows (off by default).
- **Open** and **Open folder** on each finished download. If the file was deleted from its folder, it is shown crossed out
  and can be removed from the list.
- **Search** (magnifying glass or **Ctrl+F**) by name, site, date or month, even with thousands of downloads.
- **Copied links** to files or videos are offered in the window. Nothing is downloaded without your click, and you can turn
  this off.
- **English and Portuguese**, following your Windows language. You can create or fix a language in a text file, without
  compiling anything.

</details>

<details>
<summary><b>Lua plugins (experimental)</b></summary>

- **Two are included**, to install if you want them: get the latest version of a GitHub project, and send a Telegram
  message when a download finishes.
- **Isolated**: each plugin runs in a separate process, with no access to your files, and only on the sites it declared.
  Rusc shows what it can do before you install it.
- [Write your own (pt)](plugins/README.md)

</details>

## Why Rusc

| What usually gets in the way | In Rusc |
|---|---|
| Waiting for the program to join the parts at the end | Each connection writes straight to its place; at the end the file is only renamed |
| Losing the download when the PC shuts down | Progress is saved about every 3 seconds |
| A link that expires halfway | **Update link** continues the same file |
| A heavy window open all the time | The download core stays in the tray; the window is a separate program you can close |
| Browser capture through DLL injection | Only official APIs, through an extension published in the browser stores |
| Paid version, ads or an account | Free and open source, today and always |

What no program can solve: the limits of the server and of your own internet connection.

## Common questions

<details>
<summary><b>The extension says "Rusc unavailable"</b></summary>

Update Rusc: the extension from the stores needs version 0.3.0 or later (0.3.1 on Edge). With the Microsoft Store edition,
[connect the browser](#microsoft-store-edition) and keep Rusc running in the tray.

</details>

<details>
<summary><b>A video stopped downloading</b></summary>

Sites change often. Open **Settings** and use **Check for updates** in the video components: it is the first thing to try.

</details>

<details>
<summary><b>Where are the list and the settings stored?</b></summary>

In `%LOCALAPPDATA%\Rusc Downloader`, only on your PC (the Microsoft Store edition uses its own package folder). The log for
investigating problems is `rusc-core.log`, in the same folder.

</details>

## Privacy and security

- **Nothing goes to the authors.** There is no telemetry, account or ads. Rusc talks to the sites you download from, to
  GitHub, to look for new versions, and to the sites of the plugins you turn on. See the
  [privacy policy](PRIVACY.md#english-summary).
- **Marked files.** Your downloads get the Mark of the Web through the official Windows API, so SmartScreen and Office know
  they came from the internet.
- **Scanning with Microsoft Defender**, if you turn it on: automatic when a download finishes, or on demand with a
  right-click, with the result in the list. If another antivirus is active, Rusc shows its name instead of the option.
- **Verified updates.** Rusc only installs a new version that carries the project's signature, and only after your click.
- **Found a security flaw?** Do not open an issue: follow the [security policy (pt)](SECURITY.md).

## What is next

- Videos: whole playlists and sites that need a login.
- Windows code signing for the installer, so SmartScreen does not warn about it either.

Have an idea? [Tell us here](../../issues/new/choose).

## Contributing

All help is welcome: reporting a problem, suggesting something, improving a text or sending code. Start with the
[contribution guide (pt)](CONTRIBUTING.md) and the [Code of Conduct (pt)](CODE_OF_CONDUCT.md). If Portuguese gets in the
way, open an issue in English.

| Folder | What is in it |
|---|---|
| [`crates/`](crates) | The program: core, window, browser bridge, plugin runner, translations and protocol |
| [`extension/`](extension) | The browser extension |
| [`plugins/`](plugins) | The official plugins and the guide to writing one |
| [`installer/`](installer) | The installer, the Microsoft Store package and the release scripts |
| [`docs/`](docs) | [Guide](docs/guia.md), [extension](docs/extensao.md) and [development](docs/desenvolvimento.md), in Portuguese |

## License

[GPL-3.0-or-later](LICENSE). Rusc Downloader is free and always will be.
