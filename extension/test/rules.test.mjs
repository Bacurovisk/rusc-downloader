// Testes das regras de captura: `node --test extension/test`
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  DEFAULTS, baseName, cookieHeader, extOf, hostMatches, nameFromUrl, parseList,
  shouldCapture, skipKeyHeld,
} from "../rules.js";

const MB = 1024 * 1024;
const item = (over = {}) => ({
  id: 1,
  url: "https://ex.com/arquivo.zip",
  finalUrl: "https://cdn.ex.com/arquivo.zip?token=1",
  filename: "C:\\Users\\u\\Downloads\\arquivo.zip",
  fileSize: 50 * MB,
  totalBytes: 50 * MB,
  incognito: false,
  ...over,
});

test("listas e nomes", () => {
  assert.deepEqual(parseList(" ZIP, .rar;*.7z\n mp4 "), ["zip", "rar", "7z", "mp4"]);
  assert.deepEqual(parseList(""), []);
  assert.equal(baseName("C:\\a\\b\\c.iso"), "c.iso");
  assert.equal(baseName("a/b.txt"), "b.txt");
  assert.equal(extOf("foto.JPG"), "jpg");
  assert.equal(extOf(".bashrc"), "");
  assert.equal(extOf("semextensao"), "");
  assert.equal(nameFromUrl("https://ex.com/d/meu%20arq.tar.gz?x=1"), "meu arq.tar.gz");
  assert.ok(hostMatches("dl.drive.google.com", ["drive.google.com"]));
  assert.ok(!hostMatches("notgoogle.com", ["google.com"]));
});

test("captura com as regras padrão", () => {
  assert.equal(shouldCapture(item(), DEFAULTS).capture, true);
});

test("respeita desligar, tecla, anônima e a própria extensão", () => {
  assert.equal(shouldCapture(item(), { enabled: false }).capture, false);
  assert.equal(shouldCapture(item(), DEFAULTS, { skip: true }).capture, false);
  assert.equal(shouldCapture(item({ incognito: true }), DEFAULTS).capture, false);
  assert.equal(
    shouldCapture(item({ byExtensionId: "abc" }), DEFAULTS, { ownId: "abc" }).capture,
    false,
  );
});

test("esquemas que o Rusc não baixa", () => {
  for (const url of ["blob:https://ex.com/1", "data:text/plain,oi", "file:///C:/a.zip", "ftp://x/a"]) {
    assert.equal(shouldCapture(item({ url, finalUrl: url }), DEFAULTS).capture, false, url);
  }
});

test("tamanho mínimo e tamanho desconhecido", () => {
  assert.equal(shouldCapture(item({ fileSize: 100 * 1024, totalBytes: 100 * 1024 }), DEFAULTS).capture, false);
  assert.equal(
    shouldCapture(item({ fileSize: 100 * 1024, totalBytes: 100 * 1024 }), { minSizeKB: 0 }).capture,
    true,
  );
  const unknown = item({ fileSize: -1, totalBytes: 0 });
  assert.equal(shouldCapture(unknown, DEFAULTS).capture, false);
  assert.equal(shouldCapture(unknown, { extensions: "zip" }).capture, true);
});

test("listas de extensões e sites", () => {
  assert.equal(shouldCapture(item(), { extensions: "iso exe" }).capture, false);
  assert.equal(shouldCapture(item(), { extensions: "iso zip" }).capture, true);
  assert.equal(shouldCapture(item(), { ignoreExtensions: "zip" }).capture, false);
  assert.equal(shouldCapture(item(), { ignoreHosts: "ex.com" }).capture, false);
  assert.equal(shouldCapture(item(), { ignoreHosts: "outro.com" }).capture, true);
  // sem nome do navegador, usa a URL
  assert.equal(shouldCapture(item({ filename: "" }), { extensions: "zip" }).capture, true);
});

test("cookies e tecla", () => {
  assert.equal(cookieHeader([{ name: "a", value: "1" }, { name: "b", value: "x=y" }]), "a=1; b=x=y");
  assert.equal(cookieHeader([]), "");
  assert.ok(skipKeyHeld({ altKey: true }, "alt"));
  assert.ok(!skipKeyHeld({ altKey: true }, "shift"));
  assert.ok(!skipKeyHeld({ ctrlKey: true }, "none"));
});
