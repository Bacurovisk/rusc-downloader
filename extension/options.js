import { t, translatePage } from "./i18n.js";
import { DEFAULTS, IS_FIREFOX } from "./rules.js";

translatePage();
document.title = `Rusc Downloader: ${t("rulesTitle")}`;

const form = document.getElementById("form");
const saved = document.getElementById("saved");

// No Firefox, Alt + clique num link não faz nada.
if (IS_FIREFOX) form.elements.skipKey.querySelector('[value="alt"]').remove();

function fill(s) {
  for (const [k, v] of Object.entries(s)) {
    const el = form.elements[k];
    if (!el) continue;
    if (el.type === "checkbox") el.checked = !!v;
    else el.value = v;
  }
}

function read() {
  const out = {};
  for (const k of Object.keys(DEFAULTS)) {
    const el = form.elements[k];
    if (!el) continue;
    if (el.type === "checkbox") out[k] = el.checked;
    else if (el.type === "number") out[k] = Math.max(0, Number(el.value) || 0);
    else out[k] = el.value.trim();
  }
  return out;
}

function flash(text) {
  saved.textContent = text;
  setTimeout(() => (saved.textContent = ""), 2500);
}

form.addEventListener("submit", async (e) => {
  e.preventDefault();
  await chrome.storage.sync.set(read());
  flash(t("saved"));
});

document.getElementById("reset").addEventListener("click", async () => {
  await chrome.storage.sync.set({ ...DEFAULTS });
  fill(DEFAULTS);
  flash(t("resetDone"));
});

fill(await chrome.storage.sync.get(DEFAULTS));
