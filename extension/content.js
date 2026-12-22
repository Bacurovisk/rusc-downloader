// Detecta a "tecla de pular": segurada ao clicar num link (ou pressionada
// logo antes de um download começar), deixa o próximo download com o
// navegador. Não lê nem altera nada da página.
//
// Content scripts não podem usar `import`, por isso a checagem da tecla é
// repetida aqui (a mesma de rules.js/skipKeyHeld).
(() => {
  // Os mesmos padrões de rules.js.
  const defaultKey = chrome.runtime.getURL("").startsWith("moz-extension:") ? "ctrl" : "alt";
  let key = defaultKey;
  let last = 0;

  chrome.storage.sync.get({ skipKey: defaultKey }, (s) => {
    key = s.skipKey;
  });
  chrome.storage.onChanged.addListener((changes, area) => {
    if (area === "sync" && changes.skipKey) key = changes.skipKey.newValue;
  });

  const held = (e) =>
    (key === "alt" && e.altKey) || (key === "shift" && e.shiftKey) || (key === "ctrl" && e.ctrlKey);

  const notify = (e) => {
    if (!held(e)) return;
    // Atalhos como Ctrl+C não contam: o Ctrl só vale no clique.
    if (key === "ctrl" && e.type === "keydown") return;
    const now = Date.now();
    if (now - last < 500) return; // tecla repetindo enquanto segurada
    last = now;
    try {
      chrome.runtime.sendMessage({ type: "skip-key" }).catch(() => {});
    } catch {
      // extensão recarregada: este script ficou órfão
    }
  };

  for (const type of ["keydown", "mousedown", "click", "auxclick"]) {
    window.addEventListener(type, notify, true);
  }
})();
