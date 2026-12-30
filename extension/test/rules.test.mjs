// Testes das regras de captura: `node --test extension/test`
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import {
  DEFAULTS, baseName, cookieHeader, extOf, hostMatches, isVideoPage, nameFromUrl, parseList,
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

test("páginas de vídeo não vão para o Rusc", () => {
  for (const url of [
    "https://www.youtube.com/watch?v=abc", "https://m.youtube.com/shorts/abc", "https://youtu.be/abc",
    "https://vimeo.com/123", "https://www.dailymotion.com/video/x1", "https://www.twitch.tv/videos/1",
    "https://www.twitch.tv/canal/clip/abc", "https://www.tiktok.com/@a/video/1",
    "https://www.instagram.com/reel/abc/", "https://www.facebook.com/watch?v=1",
    "https://www.facebook.com/share/v/abc/", "https://www.instagram.com/reels/abc/",
    "https://www.instagram.com/p/abc/", "https://www.instagram.com/a/reel/abc/", "https://vt.tiktok.com/abc/",
    "https://www.tiktok.com/t/abc/", "https://www.tiktok.com/@a/photo/1", "https://x.com/a/status/1", "https://mobile.twitter.com/a/status/1/video/1",
    "https://br.pinterest.com/pin/1/", "https://pinterest.com.mx/pin/1/", "https://pin.it/abc",
    "https://www.facebook.com/share/p/abc/", "https://www.facebook.com/share/abc/", "https://www.facebook.com/a/posts/pfbid0a",
    "https://www.facebook.com/groups/1/posts/2/", "https://m.facebook.com/story.php?story_fbid=1&id=2",
    "https://www.facebook.com/photo/?fbid=1", "https://www.facebook.com/a/photos/a.1/2/",
  ]) assert.equal(isVideoPage(url), true, url);
  for (const url of [
    "https://www.youtube.com/", "https://www.youtube.com/watch", "https://vimeo.com/sobre",
    "https://ex.com/video.mp4", "https://notyoutube.com/watch?v=abc", "inválida",
    "https://x.com/a", "https://www.instagram.com/a/", "https://www.instagram.com/reels/audio/1/",
    "https://pinterest.exemplo.com/pin/1/", "https://notpinterest.com/pin/1/", "https://www.facebook.com/alguem",
    "https://www.facebook.com/alguem/photos",
  ]) assert.equal(isVideoPage(url), false, url);
});

test("cookies e tecla", () => {
  assert.equal(cookieHeader([{ name: "a", value: "1" }, { name: "b", value: "x=y" }]), "a=1; b=x=y");
  assert.equal(cookieHeader([]), "");
  assert.ok(skipKeyHeld({ altKey: true }, "alt"));
  assert.ok(!skipKeyHeld({ altKey: true }, "shift"));
  assert.ok(!skipKeyHeld({ ctrlKey: true }, "none"));
});

test("traduções completas", () => {
  const file = (path) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");
  const locales = readdirSync(new URL("../_locales", import.meta.url));
  const messages = locales.map((l) => JSON.parse(file(`_locales/${l}/messages.json`)));

  const sources = ["background.js", "i18n.js", "options.js", "popup.js", "connect.js", "options.html", "popup.html", "connect.html", "manifest.json"];
  const used = new Set();
  for (const source of sources) {
    const keys = file(source).matchAll(/\bt\("(\w+)"|data-i18n[\w-]*="(\w+)"|__MSG_(\w+)__/g);
    for (const m of keys) used.add(m[1] ?? m[2] ?? m[3]);
  }

  const marks = (text) => (text.match(/\$\w+\$/g) ?? []).sort();
  locales.forEach((locale, i) => {
    assert.deepEqual(Object.keys(messages[i]).sort(), [...used].sort(), `textos de ${locale}`);
    for (const key of used) {
      assert.deepEqual(marks(messages[i][key].message), marks(messages[0][key].message), `${locale}: ${key}`);
    }
    // Limite das lojas.
    assert.ok(messages[i].description.message.length <= 132, `descrição em ${locale}`);
  });
});
