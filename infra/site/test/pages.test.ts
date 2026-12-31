import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { brotliCompressSync, constants } from "node:zlib";
import { RETURN_PAGE, returnPage } from "../build.ts";
import { CLERK } from "../src/clerk.ts";
import { MARK } from "../src/ui.ts";
import { preferred } from "../worker.ts";
import { ORIGIN, answer, pages } from "./serve.ts";

const BUDGET: Record<string, number> = {
  "index.html": 23_000,
  "sign-in.html": 12_000,
  "oauth-consent.html": 12_000,
  "device.html": 12_000,
  "privacy.html": 5_000,
  "404.html": 5_000,
};

const transferred = (html: string) =>
  brotliCompressSync(html, { params: { [constants.BROTLI_PARAM_QUALITY]: 5 } }).length;

test("every page stays within its transfer budget", () => {
  for (const [path, html] of pages) {
    const size = transferred(html);
    const budget = BUDGET[path.split("/").at(-1)!]!;
    assert.ok(size <= budget, `${path} is ${size} bytes, over its budget of ${budget}`);
  }
});

test("pages draw themselves without loading anything but icons and, when signing in, Clerk", () => {
  for (const [path, html] of pages) {
    const loaded = [
      ...html.matchAll(
        /<(?:script|img|iframe|source)[^>]*\ssrc="([^"]+)"|<link rel="(?:stylesheet|preload)"[^>]*href="([^"]+)"/g,
      ),
    ].map(([, source, link]) => source ?? link);
    const expected = /sign-in|consent|device/.test(path) ? [CLERK.script] : [];
    assert.deepEqual(loaded, expected, path);
    assert.doesNotMatch(html, /@import|url\(["']?http|@font-face/, path);
  }
});

test("the favicon is the logo, and a new one replaces the old one at once", () => {
  const favicon = readFileSync(new URL("../static/favicon.svg", import.meta.url), "utf8");
  assert.ok(favicon.includes(MARK.match(/ d="([^"]+)"/)![1]!));
  for (const [path, html] of pages) {
    const icons = [...html.matchAll(/<link rel="[^"]*icon"[^>]*href="([^"]+)"/g)].map(
      ([, href]) => href!,
    );
    assert.equal(icons.length, 3, path);
    for (const href of icons) assert.match(href, /^\/[a-z-]+\.(?:ico|svg|png)\?[0-9a-f]{8}$/, path);
  }
});

test("links within a page lead to something on it", () => {
  for (const [path, html] of pages) {
    for (const [, id] of html.matchAll(/href="#([^"]+)"/g)) {
      assert.ok(html.includes(`id="${id}"`), `${path} has no #${id}`);
    }
  }
});

test("the first supported language in the request wins", () => {
  assert.equal(preferred("zh-CN,zh;q=0.9,en;q=0.8"), "zh");
  assert.equal(preferred("en-US,en;q=0.9,zh-CN;q=0.8"), "en");
  assert.equal(preferred("fr-FR,fr;q=0.9,zh;q=0.5"), "zh");
  assert.equal(preferred("fr-FR"), "en");
  assert.equal(preferred(null), "en");
});

test("the same address answers in the visitor's language without a redirect", async () => {
  const visit = (path: string, language: string) =>
    answer(new Request(ORIGIN + path, { headers: { "accept-language": language } }));
  for (const path of ["/", "/sign-in", "/oauth-consent", "/device"]) {
    const [chinese, english] = [await visit(path, "zh-CN,zh"), await visit(path, "en-GB")];
    assert.equal(chinese.status, 200);
    assert.match(chinese.headers.get("vary")!, /accept-language/);
    assert.match(await chinese.text(), /<html lang="zh-CN">/);
    assert.match(await english.text(), /<html lang="en">/);
  }
  assert.match(await (await visit("/en", "zh-CN")).text(), /<html lang="en">/);
  assert.equal((await visit("/nothing-here", "en")).status, 404);
});

test("the sign-in pages cannot be framed and run only their own code and Clerk's", async () => {
  for (const path of ["/en/sign-in", "/zh/oauth-consent", "/en/device"]) {
    const policy = (await answer(new Request(ORIGIN + path))).headers.get(
      "content-security-policy",
    )!;
    assert.match(policy, /frame-ancestors 'none'/);
    const scripts = policy.match(/script-src ([^;]+)/)![1]!.split(" ");
    assert.match(scripts.shift()!, /^'sha256-/);
    assert.deepEqual(scripts, [
      CLERK.origin,
      "https://challenges.cloudflare.com",
      "https://*.protect.clerk.com",
    ]);
  }
});

test("the app embeds the current return page", async () => {
  assert.equal(
    readFileSync(RETURN_PAGE, "utf8"),
    await returnPage(),
    "run `npm run return-page` in infra/site",
  );
});
