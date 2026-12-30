// Segundo plano da extensão do Rusc Downloader (service worker no Chrome,
// Edge e Brave; página de eventos no Firefox).
//
// Fluxo de captura no Chrome, Edge e Brave:
// 1. O navegador começa um download e pergunta o nome do arquivo
//    (downloads.onDeterminingFilename). Nesse momento já sabemos URL final,
//    nome, tamanho e tipo, e o arquivo ainda não foi gravado.
// 2. Se as regras mandam capturar, o pedido vai para o Rusc via native
//    messaging (host "rusc.downloader" -> named pipe do núcleo). O Rusc da
//    Microsoft Store não tem esse host: com ele vale a conexão local.
// 3. Rusc aceitou: o download do navegador é cancelado e some da lista.
//    Rusc não respondeu (ou recusou): o navegador segue normalmente.
//
// O Firefox não tem onDeterminingFilename. Nele a captura parte de
// downloads.onCreated, com o download já em andamento: ele só é cancelado
// depois que o Rusc aceita, então a falha continua sem prejuízo.

import { t } from "./i18n.js";
import { callLocal, savedKey } from "./local.js";
import { DEFAULTS, baseName, cookieHeader, isVideoPage, knownSize, shouldCapture } from "./rules.js";

const HOST = "rusc.downloader";
/** Tempo máximo esperando o Rusc (inclui iniciar o núcleo, se fechado). */
const NATIVE_TIMEOUT_MS = 12000;
/** Por quanto tempo vale a tecla de pular depois de pressionada. */
const SKIP_WINDOW_MS = 4000;
/** Firefox: quanto esperar o tamanho, que só aparece depois do início. */
const SIZE_WAIT_MS = 5000;
const MENU_LINK = "rusc-download-link";
const MENU_MEDIA = "rusc-download-media";

// ---------------------------------------------------------------- utilidades

async function getSettings() {
  const stored = await chrome.storage.sync.get(DEFAULTS);
  return { ...DEFAULTS, ...stored };
}

let nextId = Date.now() % 1_000_000_000;

/** Manda um pedido ao Rusc e devolve `data`; lança erro com a mensagem do núcleo. */
function callRusc(method, params) {
  const msg = { id: ++nextId, method };
  if (params !== undefined) msg.params = params;
  const call = chrome.runtime.sendNativeMessage(HOST, msg).catch(async (e) => {
    const key = await savedKey();
    if (!key) throw e;
    return callLocal(key, msg).catch(() => {
      throw new Error(t("localUnavailable"));
    });
  }).then((resp) => {
    if (!resp) throw new Error(t("emptyAnswer"));
    if (resp.error) throw new Error(resp.error);
    return resp.data;
  });
  const timeout = new Promise((_, reject) =>
    setTimeout(() => reject(new Error(t("timedOut"))), NATIVE_TIMEOUT_MS),
  );
  return Promise.race([call, timeout]);
}

/** `storeId`: no Firefox, a aba contêiner de onde veio o download. */
async function cookiesFor(url, storeId) {
  try {
    const list = await chrome.cookies.getAll(storeId ? { url, storeId } : { url });
    return cookieHeader(list) || undefined;
  } catch {
    return undefined;
  }
}

/** Envia um download ao Rusc. Lança erro se não deu certo. */
async function sendToRusc({ url, referrer, fileName, storeId }) {
  const settings = await getSettings();
  const params = {
    url,
    referrer: referrer || undefined,
    file_name: fileName || undefined,
    cookies: await cookiesFor(url, storeId),
    user_agent: navigator.userAgent,
  };
  const data = await callRusc("add", params);
  if (settings.showWindow) {
    callRusc("show_window").catch(() => {});
  }
  return data;
}

function flashBadge(text, color) {
  chrome.action.setBadgeBackgroundColor({ color });
  chrome.action.setBadgeText({ text });
  setTimeout(() => refreshBadge(), 4000);
}

async function refreshBadge() {
  chrome.action.setTitle({ title: "Rusc Downloader" });
  const { enabled } = await getSettings();
  chrome.action.setBadgeBackgroundColor({ color: "#777" });
  chrome.action.setBadgeText({ text: enabled ? "" : "OFF" });
}

// --------------------------------------------------------- tecla de pular

async function markSkip(ms) {
  await chrome.storage.session.set({ skipUntil: Date.now() + ms });
}

/** Consome a marca de "pular": vale para um único download. */
async function consumeSkip() {
  const { skipUntil = 0 } = await chrome.storage.session.get("skipUntil");
  if (Date.now() < skipUntil) {
    await chrome.storage.session.set({ skipUntil: 0 });
    return true;
  }
  return false;
}

// ------------------------------------------------------------------ captura

async function handleDownload(item, suggest) {
  let answered = false;
  const letBrowserContinue = () => {
    if (!answered) {
      answered = true;
      try {
        suggest();
      } catch {
        // download já resolvido por outra extensão
      }
    }
  };
  try {
    const settings = await getSettings();
    // Downloads que a própria extensão iniciou (fallback) não consomem a tecla.
    const ownId = chrome.runtime.id;
    const skip = item.byExtensionId === ownId ? false : await consumeSkip();
    const decision = shouldCapture(item, settings, { skip, ownId });
    if (!decision.capture) {
      letBrowserContinue();
      return;
    }
    await sendToRusc({
      url: item.finalUrl || item.url,
      referrer: item.referrer,
      fileName: baseName(item.filename),
    });
    answered = true; // o cancelamento encerra a pergunta do nome
    await chrome.downloads.cancel(item.id);
    await chrome.downloads.erase({ id: item.id }).catch(() => {});
    flashBadge("✓", "#1F6FEB");
  } catch (e) {
    console.warn("Rusc: download fica com o navegador:", e?.message ?? e);
    if (!answered) flashBadge("!", "#C62828");
    letBrowserContinue();
  }
}

/** Situação atual do download, ou undefined se ele não está mais na lista. */
async function currentItem(id) {
  return (await chrome.downloads.search({ id }))[0];
}

/** Espera o tamanho aparecer (ou o download acabar, ou o tempo esgotar). */
async function waitForSize(item) {
  const deadline = Date.now() + SIZE_WAIT_MS;
  let current = item;
  while (current?.state === "in_progress" && knownSize(current) === null && Date.now() < deadline) {
    await new Promise((resolve) => setTimeout(resolve, 100));
    current = await currentItem(item.id);
  }
  return current;
}

/** Captura no Firefox: o download já começou e segue até o Rusc aceitar. */
async function handleStarted(created) {
  if (created.state !== "in_progress") return;
  try {
    const ownId = chrome.runtime.id;
    const settings = await getSettings();
    const skip = created.byExtensionId === ownId ? false : await consumeSkip();
    const ctx = { skip, ownId };
    // Só espera o tamanho se é ele que falta para decidir.
    if (!shouldCapture({ ...created, fileSize: Number.MAX_SAFE_INTEGER }, settings, ctx).capture) return;
    const item = await waitForSize(created);
    if (!item || !shouldCapture(item, settings, ctx).capture) return;

    // Abrir o Rusc pode levar segundos. Se nesse meio-tempo o download
    // terminou ou foi cancelado, não há mais o que entregar.
    await callRusc("hello", { client: "rusc-extension", protocol: 1 });
    if ((await currentItem(item.id))?.state !== "in_progress") return;

    await sendToRusc({
      url: item.finalUrl || item.url,
      referrer: item.referrer,
      fileName: baseName(item.filename),
      storeId: item.cookieStoreId,
    });
    // Falha se ele terminou neste instante: aí sobra apagar a cópia.
    await chrome.downloads.cancel(item.id).catch(() => {});
    if ((await currentItem(item.id))?.state === "complete") {
      await chrome.downloads.removeFile(item.id).catch(() => {});
    }
    await chrome.downloads.erase({ id: item.id }).catch(() => {});
    flashBadge("✓", "#1F6FEB");
  } catch (e) {
    console.warn("Rusc: download fica com o navegador:", e?.message ?? e);
    flashBadge("!", "#C62828");
  }
}

// Registrado no topo, de forma síncrona: o segundo plano pode ser acordado
// justamente por este evento.
if (chrome.downloads.onDeterminingFilename) {
  chrome.downloads.onDeterminingFilename.addListener((item, suggest) => {
    handleDownload(item, suggest);
    return true; // vamos chamar suggest() depois (assíncrono)
  });
} else {
  chrome.downloads.onCreated.addListener(handleStarted);
}

// ---------------------------------------------------------- menu de contexto

function createMenus() {
  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({
      id: MENU_LINK,
      title: t("menuLink"),
      contexts: ["link"],
    });
    chrome.contextMenus.create({
      id: MENU_MEDIA,
      title: t("menuMedia"),
      contexts: ["video", "audio", "image"],
    });
  });
}

chrome.runtime.onInstalled.addListener(() => {
  createMenus();
  refreshBadge();
});
chrome.runtime.onStartup.addListener(() => {
  createMenus();
  refreshBadge();
});

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  const url = info.menuItemId === MENU_LINK ? info.linkUrl : info.srcUrl;
  if (!url) return;
  if (!/^https?:/i.test(url)) {
    // blob:, data: etc. só existem dentro do navegador.
    chrome.downloads.download({ url });
    return;
  }
  if (isVideoPage(url)) {
    chrome.action.setTitle({ title: t("videoPage") });
    flashBadge("!", "#C62828");
    return;
  }
  try {
    await sendToRusc({ url, referrer: info.pageUrl || tab?.url, storeId: tab?.cookieStoreId });
    flashBadge("✓", "#1F6FEB");
  } catch (e) {
    console.warn("Rusc indisponível; baixando pelo navegador:", e?.message ?? e);
    flashBadge("!", "#C62828");
    // Iniciado pela extensão: a captura deixa passar (byExtensionId).
    chrome.downloads.download({ url });
  }
});

// ------------------------------------------------- mensagens (popup/páginas)

chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
  switch (msg?.type) {
    case "skip-key":
      markSkip(SKIP_WINDOW_MS);
      return false;
    case "skip-next":
      markSkip(60_000).then(() => sendResponse({ ok: true }));
      return true;
    case "status":
      callRusc("hello", { client: "rusc-extension", protocol: 1 })
        .then((data) => sendResponse({ ok: true, version: data?.hello?.server_version }))
        .catch((e) => sendResponse({ ok: false, error: String(e?.message ?? e) }));
      return true;
    case "open-window":
      callRusc("show_window")
        .then(() => sendResponse({ ok: true }))
        .catch((e) => sendResponse({ ok: false, error: String(e?.message ?? e) }));
      return true;
    default:
      return false;
  }
});

chrome.storage.onChanged.addListener((changes, area) => {
  if (area === "sync" && "enabled" in changes) refreshBadge();
});
