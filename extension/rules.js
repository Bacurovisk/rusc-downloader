// Regras de captura: funções puras, sem APIs do navegador (testadas com
// `node --test extension/test`).

/** Páginas e segundo plano da extensão no Firefox. */
export const IS_FIREFOX = globalThis.location?.protocol === "moz-extension:";

/** Configurações padrão (guardadas em chrome.storage.sync). */
export const DEFAULTS = Object.freeze({
  /** Captura ligada. */
  enabled: true,
  /** Só captura arquivos a partir deste tamanho (KB). 0 = qualquer tamanho. */
  minSizeKB: 1024,
  /** Extensões capturadas (vazio = todas). Ex.: "zip rar exe iso mp4". */
  extensions: "",
  /** Extensões que ficam sempre com o navegador. */
  ignoreExtensions: "",
  /** Sites (domínios) que ficam sempre com o navegador; vale para subdomínios. */
  ignoreHosts: "",
  /** Tecla que, segurada ao clicar, deixa o download com o navegador: alt, shift, ctrl ou none.
   *  O padrão muda no Firefox porque nele Alt + clique num link não faz nada. */
  skipKey: IS_FIREFOX ? "ctrl" : "alt",
  /** Mostra a janela do Rusc quando um download é capturado. */
  showWindow: true,
});

/** "zip, .RAR;7z" -> ["zip", "rar", "7z"] */
export function parseList(text) {
  return String(text ?? "")
    .toLowerCase()
    .split(/[\s,;]+/)
    .map((t) => t.replace(/^\*?\.+/, "").trim())
    .filter(Boolean);
}

/** Nome do arquivo sem a pasta (aceita / e \). */
export function baseName(path) {
  const parts = String(path ?? "").split(/[\\/]/);
  return parts[parts.length - 1] ?? "";
}

/** Extensão em minúsculas, sem ponto ("" se não houver). */
export function extOf(name) {
  const base = baseName(name);
  const i = base.lastIndexOf(".");
  return i > 0 ? base.slice(i + 1).toLowerCase() : "";
}

/** Nome do arquivo a partir do caminho da URL (último segmento). */
export function nameFromUrl(url) {
  try {
    const u = new URL(url);
    const seg = u.pathname.split("/").filter(Boolean).pop() ?? "";
    return decodeURIComponent(seg);
  } catch {
    return "";
  }
}

/**
 * Página de vídeo que o Rusc baixaria com o yt-dlp? A extensão não envia essas
 * páginas: as lojas proíbem facilitar o download de mídia protegida. A lista é
 * a de `is_video_page` e `is_social_post`, em crates/rusc-core/src/video.rs.
 */
export function isVideoPage(url) {
  let u;
  try {
    u = new URL(url);
  } catch {
    return false;
  }
  const host = u.hostname.replace(/^(www|m|music|mobile)\./, "");
  const [a, b, c, d] = u.pathname.split("/").filter(Boolean);
  if (/^(.+\.)?pinterest\.(com|\w\w)(\.(com|\w\w))?$/.test(host)) return a === "pin" && !!b;
  switch (host) {
    case "youtube.com":
      return (a === "watch" && !!u.searchParams.get("v")) || (["shorts", "live"].includes(a) && !!b);
    case "youtu.be":
    case "dai.ly":
    case "fb.watch":
    case "clips.twitch.tv":
    case "vm.tiktok.com":
    case "vt.tiktok.com":
    case "pin.it":
      return !!a;
    case "vimeo.com":
      return /^\d+$/.test(a ?? "");
    case "dailymotion.com":
      return a === "video" && !!b;
    case "twitch.tv":
      return (a === "videos" && !!b) || (b === "clip" && !!c);
    case "tiktok.com":
      return (["video", "photo"].includes(b) && !!c) || (a === "t" && !!b);
    case "x.com":
    case "twitter.com":
      return b === "status" && !!c;
    case "instagram.com":
      return (["reel", "reels", "tv", "p"].includes(a) && !!b && !c) || (["reel", "p"].includes(b) && !!c);
    case "facebook.com":
      return (a === "reel" && !!b) || b === "videos" || (["watch", "video.php"].includes(a) && !!u.searchParams.get("v"))
        || (a === "share" && !!b && (!c || ["v", "r", "p"].includes(b))) || (b === "posts" && !!c)
        || (a === "groups" && ["posts", "permalink"].includes(c) && !!d)
        || (["permalink.php", "story.php"].includes(a) && !!u.searchParams.get("story_fbid"))
        || (["photo", "photo.php"].includes(a) && !!u.searchParams.get("fbid"))
        || (b === "photos" && /^\d+$/.test(u.pathname.split("/").filter(Boolean).at(-1)));
    default:
      return false;
  }
}

/** O host é um dos domínios da lista (ou subdomínio deles)? */
export function hostMatches(host, patterns) {
  const h = String(host ?? "").toLowerCase();
  return patterns.some((p) => h === p || h.endsWith("." + p));
}

/** Tamanho conhecido em bytes, ou null. */
export function knownSize(item) {
  for (const n of [item.fileSize, item.totalBytes]) {
    if (Number.isFinite(n) && n > 0) return n;
  }
  return null;
}

/**
 * Decide se um download do navegador vai para o Rusc.
 * `item` é um chrome.downloads.DownloadItem; `ctx.skip` indica que o usuário
 * segurou a tecla de pular. Devolve { capture, reason }.
 */
export function shouldCapture(item, settings, ctx = {}) {
  const s = { ...DEFAULTS, ...settings };
  const no = (reason) => ({ capture: false, reason });
  if (!s.enabled) return no("captura desligada");
  if (ctx.skip) return no("tecla de pular");
  if (item.incognito) return no("janela anônima");
  if (ctx.ownId && item.byExtensionId === ctx.ownId) return no("iniciado pela extensão");

  const url = item.finalUrl || item.url || "";
  let host;
  try {
    const u = new URL(url);
    if (u.protocol !== "http:" && u.protocol !== "https:") return no("esquema não suportado");
    host = u.hostname;
  } catch {
    return no("URL inválida");
  }
  if (hostMatches(host, parseList(s.ignoreHosts))) return no("site ignorado");

  const name = baseName(item.filename) || nameFromUrl(url);
  const ext = extOf(name);
  const wanted = parseList(s.extensions);
  const listed = wanted.length > 0 && wanted.includes(ext);
  if (wanted.length > 0 && !listed) return no("extensão fora da lista");
  if (ext && parseList(s.ignoreExtensions).includes(ext)) return no("extensão ignorada");

  const size = knownSize(item);
  if (size === null) {
    // Tamanho desconhecido costuma ser página gerada na hora (ou POST),
    // que o Rusc não conseguiria repetir. Só captura se a extensão foi
    // pedida explicitamente.
    return listed ? { capture: true, reason: "extensão listada" } : no("tamanho desconhecido");
  }
  if (size < Number(s.minSizeKB || 0) * 1024) return no("menor que o mínimo");
  return { capture: true, reason: "regras atendidas" };
}

/** Monta o cabeçalho Cookie a partir de chrome.cookies.getAll. */
export function cookieHeader(cookies) {
  return (cookies ?? [])
    .filter((c) => c && c.name !== undefined)
    .map((c) => `${c.name}=${c.value}`)
    .join("; ");
}

/** A tecla configurada está segurada neste evento de teclado/mouse? */
export function skipKeyHeld(event, key) {
  switch (key) {
    case "alt":
      return !!event.altKey;
    case "shift":
      return !!event.shiftKey;
    case "ctrl":
      return !!event.ctrlKey;
    default:
      return false;
  }
}
