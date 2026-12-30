// Conexão local com o Rusc da Microsoft Store, que não consegue se registrar
// nos navegadores para o native messaging. O formato e o porquê de cada passo
// estão em crates/rusc-core/src/local.rs: mudar os dois juntos.

/** As mesmas portas do Rusc. Várias porque os usuários do PC dividem o 127.0.0.1. */
const PORTS = [47600, 47601, 47602, 47603];
const HELLO_TIMEOUT_MS = 4000;

const hex = (bytes) => [...new Uint8Array(bytes)].map((b) => b.toString(16).padStart(2, "0")).join("");
const unhex = (text) => new Uint8Array(text.match(/../g).map((b) => parseInt(b, 16)));
const randomHex = () => hex(crypto.getRandomValues(new Uint8Array(16)));

/** HMAC-SHA256 das partes, cada uma precedida do tamanho (u32 big-endian). */
export async function mac(key, ...parts) {
  const algorithm = { name: "HMAC", hash: "SHA-256" };
  const secret = await crypto.subtle.importKey("raw", unhex(key), algorithm, false, ["sign"]);
  const chunks = parts.flatMap((part) => {
    const bytes = new TextEncoder().encode(part);
    const size = new Uint8Array(4);
    new DataView(size.buffer).setUint32(0, bytes.length);
    return [size, bytes];
  });
  return hex(await crypto.subtle.sign("HMAC", secret, await new Blob(chunks).arrayBuffer()));
}

/** Diz ao Rusc qual chave usar, sem revelá-la. */
export const keyId = async (key) => (await mac(key, "id")).slice(0, 16);

/** Chave deste navegador, ou undefined se ele nunca foi conectado. */
export const savedKey = async () => (await chrome.storage.local.get("localKey")).localKey;

/** Link que pede ao Rusc para aceitar este navegador (e o abre, se fechado). */
export async function pairingLink(browser) {
  let key = await savedKey();
  if (!key) {
    key = randomHex();
    await chrome.storage.local.set({ localKey: key });
  }
  return `rusc://pair?key=${key}&browser=${browser}`;
}

async function post(port, path, body, signal) {
  const resp = await fetch(`http://127.0.0.1:${port}${path}`, {
    method: "POST",
    body: JSON.stringify(body),
    credentials: "omit",
    cache: "no-store",
    redirect: "error",
    signal,
  });
  if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
  return resp.json();
}

/** Acha a porta do Rusc: só vale quem prova que conhece a chave. */
async function findRusc(key, id) {
  const signal = AbortSignal.timeout(HELLO_TIMEOUT_MS);
  return Promise.any(PORTS.map(async (port) => {
    const mine = randomHex();
    const { nonce, proof } = await post(port, "/hello", { key_id: id, nonce: mine }, signal);
    if (proof !== await mac(key, "server", mine, nonce, String(port))) throw new Error("não é o Rusc");
    return { port, nonce };
  }));
}

/** Manda um pedido e devolve a resposta, no mesmo formato do native messaging.
 *  Lança erro se o Rusc está fechado ou não aceitou este navegador. */
export async function callLocal(key, msg) {
  const id = await keyId(key);
  const { port, nonce } = await findRusc(key, id);
  const payload = JSON.stringify(msg);
  const sign = await mac(key, "client", nonce, payload, String(port));
  return post(port, "/call", { key_id: id, nonce, payload, mac: sign });
}
