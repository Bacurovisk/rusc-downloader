// Página que conecta este navegador ao Rusc da Microsoft Store.
import { t, translatePage } from "./i18n.js";
import { pairingLink } from "./local.js";
import { IS_FIREFOX } from "./rules.js";

/** Tempo para responder às perguntas do navegador e do Rusc. */
const WAIT_MS = 120_000;

translatePage();
document.title = `Rusc Downloader: ${t("connectTitle")}`;

const button = document.getElementById("connect");
const status = document.getElementById("status");

function browserName() {
  if (IS_FIREFOX) return "firefox";
  if (navigator.brave) return "brave";
  return navigator.userAgent.includes("Edg/") ? "edge" : "chrome";
}

function show(text, className = "") {
  status.textContent = text;
  status.className = className;
}

/** Num quadro escondido no Firefox: lá, sem o Rusc da loja instalado, abrir o
 *  link trocaria esta página por uma de erro. */
function openLink() {
  if (!IS_FIREFOX) {
    location.href = link;
    return;
  }
  document.querySelector("iframe")?.remove();
  const frame = document.createElement("iframe");
  frame.hidden = true;
  frame.src = link;
  document.body.append(frame);
}

async function check() {
  const r = await chrome.runtime.sendMessage({ type: "status" });
  if (r?.ok) show(t("connected", r.version ?? "").trim(), "ok");
  return !!r?.ok;
}

const link = await pairingLink(browserName());

button.addEventListener("click", async () => {
  button.disabled = true;
  show(t("connectWaiting"));
  openLink();
  const deadline = Date.now() + WAIT_MS;
  let done = false;
  while (!done && Date.now() < deadline) {
    await new Promise((resolve) => setTimeout(resolve, 1000));
    done = await check();
  }
  if (!done) show(t("connectFailed"), "error");
  button.disabled = false;
});

await check();
