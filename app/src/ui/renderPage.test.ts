import { expect, test } from "nsh/test";
import { clampHeight, mermaidDocument, readFrameQuote, readHeight, readWheel, renderDocument, RENDER_POLICY, SCROLL_SCRIPT } from "./renderPage";

test("interactive results may offer bounded plain text but cannot issue actions", () => {
  expect(readFrameQuote('{"quote":"Width: 225 px"}')).toBe("Width: 225 px");
  for (const data of ['{"quote":"a","open":"file"}', '{"quote":true}', '{"quote":""}', '{"height":1}', "bad", JSON.stringify({ quote: "a".repeat(4097) })]) {
    expect(readFrameQuote(data)).toBe(null);
  }
});

test("a page opens with the network-blocking policy before any of its own markup", () => {
  const page = renderDocument("<!DOCTYPE html><html><head><link rel=stylesheet href=https://x.test/a.css></head><img src=https://x.test/b.png>", "dark", { watch: true });
  const policy = page.indexOf('http-equiv="Content-Security-Policy"');
  expect(page.startsWith("<!doctype html><html><head><meta http-equiv=\"Content-Security-Policy\"")).toBe(true);
  expect(policy).toBeLessThan(page.indexOf("https://x.test"));
  expect(page.match(/<!doctype/gi)?.length).toBe(1);
  for (const directive of ["default-src 'none'", "connect-src 'none'", "form-action 'none'", "frame-src 'none'", "base-uri 'none'", "img-src data:"]) {
    expect(RENDER_POLICY).toContain(directive);
  }
  expect(RENDER_POLICY).not.toContain("http");
  expect(page).toContain("color-scheme:dark;");
  expect(page).toContain("--chart-6:");
  expect(page).toContain("window.s1Watch();");
});

test("a diagram page keeps its source and library inside their scripts", () => {
  const page = mermaidDocument("flowchart LR\n  A[\"</script><img src=x>\"] --> B", "var s = '</script>';", "light", false);
  expect(page).not.toContain("</script><img");
  expect(page).toContain("\\u003c/script>\\u003cimg src=x>");
  expect(page).toContain("var s = '<\\/script>';");
  expect(page).toContain('"securityLevel":"strict"');
  expect(page).not.toContain("window.s1Watch();<");
});

test("the frame accepts nothing but a height and clamps it", () => {
  expect(readHeight('{"height":320}')).toBe(320);
  expect(readHeight('{"height":0}')).toBe(0);
  for (const data of ['{"height":320,"open":"https://x.test"}', '{"open":"https://x.test"}', '[320]', "320", '{"height":"320"}', '{"height":-1}', "not json", '{"height":1e999}']) {
    expect(readHeight(data)).toBe(null);
  }
  expect(clampHeight(10)).toBe(80);
  expect(clampHeight(1e9)).toBe(2000);
  expect(clampHeight(120.2)).toBe(121);
  expect(clampHeight(1e9, 20_000)).toBe(20_000);
  expect(clampHeight(5000, 20_000)).toBe(5000);
});

test("the frame forwards a bounded wheel delta and nothing else", () => {
  expect(readWheel(JSON.stringify({ wheel: 42 }))).toBe(42);
  expect(readWheel(JSON.stringify({ wheel: -90000 }))).toBe(-4000);
  expect(readWheel(JSON.stringify({ wheel: 0 }))).toBeNull();
  expect(readWheel(JSON.stringify({ wheel: "1" }))).toBeNull();
  expect(readWheel(JSON.stringify({ wheel: 1, height: 2 }))).toBeNull();
  expect(renderDocument("<p>x</p>", "dark", { watch: true })).toContain("{ passive: false }");
});

test("a watched page carries the script that lets a cut page scroll, and a diagram does not", () => {
  expect(SCROLL_SCRIPT).not.toContain("<");
  expect(renderDocument("<p>x</p>", "dark", { watch: true })).toContain(SCROLL_SCRIPT);
  expect(renderDocument("<p>x</p>", "dark", { watch: false })).not.toContain(SCROLL_SCRIPT);
});
