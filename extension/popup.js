import { DEFAULTS } from "./rules.js";

const $ = (id) => document.getElementById(id);
const KEY_NAMES = { alt: "Alt", shift: "Shift", ctrl: "Ctrl" };

const settings = await chrome.storage.sync.get(DEFAULTS);
$("enabled").checked = settings.enabled;
$("enabled").addEventListener("change", (e) => chrome.storage.sync.set({ enabled: e.target.checked }));
$("hint").textContent = KEY_NAMES[settings.skipKey]
  ? `Dica: segure ${KEY_NAMES[settings.skipKey]} ao clicar para baixar pelo navegador.`
  : "";

$("options").addEventListener("click", (e) => {
  e.preventDefault();
  chrome.runtime.openOptionsPage();
});

$("skip").addEventListener("click", async () => {
  await chrome.runtime.sendMessage({ type: "skip-next" });
  $("skip").textContent = "Próximo pulado ✓";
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
    ? `Conectado ao Rusc ${r.version ?? ""}`.trim()
    : `Rusc indisponível: ${r?.error ?? "sem resposta"}. Os downloads ficam com o navegador.`;
}

showStatus(await chrome.runtime.sendMessage({ type: "status" }));
