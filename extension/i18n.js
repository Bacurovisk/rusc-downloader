// Textos da extensão, no idioma do navegador (_locales; sem tradução, inglês).

/** Texto de _locales/<idioma>/messages.json. */
export const t = (key, ...values) => chrome.i18n.getMessage(key, values.map(String));

/** Preenche a página: data-i18n é o texto; data-i18n-title e -placeholder, os atributos. */
export function translatePage() {
  document.documentElement.lang = t("lang");
  for (const el of document.querySelectorAll("[data-i18n]")) el.textContent = t(el.dataset.i18n);
  for (const attr of ["title", "placeholder"]) {
    for (const el of document.querySelectorAll(`[data-i18n-${attr}]`)) {
      el.setAttribute(attr, t(el.getAttribute(`data-i18n-${attr}`)));
    }
  }
}
