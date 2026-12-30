import { t, translatePage } from "./i18n.js";
import { DEFAULTS } from "./rules.js";

translatePage();

const $ = (id) => document.getElementById(id);
const KEY_NAMES = { alt: "Alt", shift: "Shift", ctrl: "Ctrl" };

const settings = await chrome.storage.sync.get(DEFAULTS);
$("enabled").checked = settings.enabled;
$("enabled").addEventListener("change", (e) => chrome.storage.sync.set({ enabled: e.target.checked }));
$("hint").textContent = KEY_NAMES[settings.skipKey]
  ? t("skipHint", KEY_NAMES[settings.skipKey])
  : "";

$("options").addEventListener("click", (e) => {
  e.preventDefault();
  chrome.runtime.openOptionsPage();
});

$("skip").addEventListener("click", async () => {
  await chrome.runtime.sendMessage({ type: "skip-next" });
  $("skip").textContent = t("skipNextDone");
  $("skip").disabled = true;
});

$("open").addEventListener("click", async () => {
  const r = await chrome.runtime.sendMessage({ type: "open-window" });
  if (r?.ok) window.close();
  else showStatus(r);
});

function showStatus(r) {
  const el = $("status");
  el.className = r?.ok ? "ok" : "error";
  el.textContent = r?.ok
    ? t("connected", r.version ?? "").trim()
    : t("unavailable", r?.error ?? t("noAnswer"));
  $("connect-row").hidden = !!r?.ok;
}

showStatus(await chrome.runtime.sendMessage({ type: "status" }));
