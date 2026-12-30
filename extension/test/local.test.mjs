// Conexão local, contra um Rusc de mentira: `node --test extension/test/local.test.mjs`
import { test } from "node:test";
import assert from "node:assert/strict";
import { callLocal, keyId, mac } from "../local.js";

const KEY = "000102030405060708090a0b0c0d0e0f";

test("mesmas provas do Rusc", async () => {
  // Os mesmos valores estão em crates/rusc-core/src/local.rs.
  assert.equal(await keyId(KEY), "13b3c45c76d4a6f4");
  assert.equal(
    await mac(KEY, "client", "ab", '{"é":1}', "47600"),
    "1119c65934f571955fdf8b6d60a51ad803145974e05168c1e2471cccb4a8986f",
  );
});

/** Troca o fetch: `ports` diz a chave e a porta que cada um usa na prova. */
function fakeRusc(ports, calls) {
  globalThis.fetch = async (url, { body }) => {
    const { port, pathname } = new URL(url);
    const rusc = ports[port];
    if (!rusc) throw new TypeError("fechada");
    const req = JSON.parse(body);
    if (pathname === "/hello") {
      const proof = await mac(rusc.key, "server", req.nonce, "n1", rusc.claims ?? port);
      return Response.json({ nonce: "n1", proof });
    }
    calls.push({ port, req });
    return Response.json({ id: 1, data: "ok" });
  };
}

test("fala só com quem conhece a chave", async () => {
  const calls = [];
  fakeRusc({ 47600: { key: "ff".repeat(16) }, 47602: { key: KEY } }, calls);
  assert.deepEqual(await callLocal(KEY, { id: 1, method: "hello" }), { id: 1, data: "ok" });
  assert.equal(calls.length, 1);
  assert.equal(calls[0].port, "47602");
  const { nonce, payload, mac: sign } = calls[0].req;
  assert.equal(sign, await mac(KEY, "client", nonce, payload, "47602"));
});

test("não manda nada a um impostor", async () => {
  const calls = [];
  // Um com a chave errada e outro repassando a prova feita para outra porta.
  fakeRusc({ 47600: { key: "ff".repeat(16) }, 47601: { key: KEY, claims: "47600" } }, calls);
  await assert.rejects(callLocal(KEY, { id: 1, method: "add", params: { cookies: "s=1" } }));
  assert.equal(calls.length, 0);
});
