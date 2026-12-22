import { expect, test } from "nsh/test";
import { crop, displayRect, fit, pageFile, pageSource, relativeMark, sameDocument } from "./surface";
import { externalPorts, mappedAddress } from "./forward";
import type { BrowserPorts, ItemView } from "../../../store/types";
import { recentServerLinks } from "./BrowserPanel";

test("server discovery skips unrelated details and refreshes only the output that changed", () => {
  const ids = Array.from({ length: 100 }, (_, i) => String(i));
  const idsRead: string[] = [];
  let parsed = 0;
  const output = (address: string) => ({
    kind: "execCommand", text: "", outputHead: "",
    get outputTail() { parsed++; return address; },
  } as ItemView);
  const commands = new Map([["1", output("localhost:1000")], ["44", output("localhost:3000")], ["98", output("localhost:4000")]]);
  const recent = recentServerLinks();
  const feed = {
    rowItems: () => ({ ids, appendedTo: undefined, item: (id: string) => commands.get(id) ?? { kind: "editDiff" } as ItemView }),
    item: (id: string) => { idsRead.push(id); return commands.get(id); },
  };
  expect(recent(feed)).toEqual(["http://localhost:4000/", "http://localhost:3000/"]);
  expect(idsRead).toEqual(["98", "44"]);
  commands.set("98", output("https://example.org/ localhost:5000"));
  expect(recent(feed)).toEqual(["http://localhost:5000/", "http://localhost:3000/"]);
  expect(parsed).toBe(3);
});

test("phone margins do not change a pointer's CSS location or selection", () => {
  const page = { width: 390, height: 844 };
  const frame = fit({ width: 336, height: 800 }, page, 12);
  expect(frame).toEqual({ x: 12, y: 63, width: 312, height: 675 });
  expect(displayRect({ x: 195, y: 422, width: 195, height: 422 }, frame, page))
    .toEqual({ left: 156, top: 337.5, width: 156, height: 337.5 });
});

test("remote links retain their logical port and never fall through to an occupied local server", () => {
  const mappings = [{ remote: 3000, local: 52000 }];
  const logical = "http://localhost:3000/docs?q=demo#example";
  const local = "http://localhost:52000/docs?q=demo#example";
  expect(mappedAddress(logical, [])).toBe(undefined);
  expect(mappedAddress(logical, mappings)).toBe(local);
  expect(mappedAddress(local, mappings, true)).toBe(logical);
  expect(mappedAddress("https://example.org/", mappings)).toBe("https://example.org/");
});

test("discovery keeps the WebView source and startup script stable until the page itself moves", () => {
  const url = "http://localhost:3000/edit";
  const mappings = [{ remote: 3000, local: 52000 }, { remote: 8000, local: 8000 }];
  const original = pageSource(url, mappings);
  expect(original).toEqual({ url: "http://localhost:52000/edit", routes: { 3000: 52000 } });
  const updated = [...mappings, { remote: 8080, local: 51800 }];
  expect(pageSource(url, updated, original)).toBe(original);
  expect(pageSource(url + "/more", updated, original)?.routes).toEqual({ 3000: 52000, 8080: 51800 });
  expect(pageSource(url, [{ remote: 3000, local: 52100 }], original)?.url).toBe("http://localhost:52100/edit");
  expect(pageSource(url, [], original)).toBe(undefined);
  expect(pageSource(url, null)).toEqual({ url, routes: null });
});

test("pages served for a file show its path and web pages never do", () => {
  const bases = new Set(["http://127.0.0.1:52000/api/assets/old/", "http://127.0.0.1:52000/api/assets/new/"]);
  const at = (name: string) => pageFile("http://127.0.0.1:52000/api/assets/" + name, bases, "docs/report.html");
  expect(at("new/report.html#costs")).toEqual({ path: "docs/report.html", rest: "report.html#costs" });
  expect(at("old/charts/%E5%9B%BE.html")?.path).toBe("docs/charts/图.html");
  expect(at("other/report.html")).toBe(undefined);
  expect(pageFile("http://localhost:3000/report.html", bases, "docs/report.html")).toBe(undefined);
  expect(pageFile("http://127.0.0.1:52000/api/assets/new/a.html", bases, "a.html")?.path).toBe("a.html");
});

test("document pins scroll with the page and fixed elements stay in place", () => {
  const page = { width: 600, height: 540, document: 4 };
  const rect = { x: 120, y: 65, width: 46, height: 30 };
  const point = { x: 135, y: 74 };
  const mark = {
    id: "1", offset: 0, tint: 0, document: 4, point,
    hit: { tag: "button", name: "Pick", selector: "#pick", context: "Pick", rect, scroll: { x: 2, y: 15 }, fixed: false, ancestor: 0 },
  };
  const scroll = { x: 17, y: 35 };
  expect(relativeMark(mark, page, scroll)).toEqual({ ...rect, x: 105, y: 45, point: { x: 120, y: 54 } });
  expect(relativeMark(mark, page, { x: 0, y: 240 })).toBe(undefined);
  expect(relativeMark(mark, { ...page, document: 5 }, scroll)).toBe(undefined);
  expect(relativeMark({ ...mark, hit: { ...mark.hit, fixed: true } }, page, scroll)).toEqual({ ...rect, point });
});

test("snapshot crops include padding and stay inside a scaled WebView", () => {
  expect(crop({ x: 0, y: 6, width: 94, height: 94 }, { width: 200, height: 100 }))
    .toEqual({ x: 0, y: 0, width: 0.5, height: 1 });
  expect(crop({ x: 106, y: 56, width: 94, height: 44 }, { width: 200, height: 100 }))
    .toEqual({ x: 0.5, y: 0.5, width: 0.5, height: 0.5 });
});

test("page history messages cannot change the trusted origin or cross a forwarded port", () => {
  const active = { title: "Edit", url: "http://localhost:3000/", canGoBack: true, canGoForward: false, loading: false };
  const physical = "http://localhost:52000/";
  const next = { url: physical + "edit", title: "Draft", forward: true };
  expect(sameDocument(physical, active, next)).toEqual({ ...active, url: next.url, title: next.title, canGoForward: true });
  expect(sameDocument(physical, { ...active, loading: true }, next)).toBe(undefined);
  for (const url of [active.url, "http://localhost:52001/", "https://localhost:52000/", "https://external.test/", "file:///home"]) {
    expect(sameDocument(physical, active, { url })).toBe(undefined);
  }
});

test("external browser links share forwarders and ignore late replies after leaving the conversation", async () => {
  const replies: ((ports: BrowserPorts) => void)[] = [];
  const reply = (index: number, event: BrowserPorts) => {
    const receive = replies[index];
    if (!receive) throw new Error("Expected a port subscription");
    receive(event);
  };
  const released: number[] = [];
  const ports = externalPorts((env, port, receive) => {
    expect([env, port]).toEqual(["host", 3000]);
    const index = replies.push(receive);
    return () => { released.push(index); };
  });
  const pending = ports.acquire("host", "http://localhost:3000/first");
  const clicked = ports.acquire("host", "http://localhost:3000/another");
  const event = { mappings: [{ remote: 3000, local: 55000 }] };
  reply(0, event);
  reply(1, event);
  expect(await pending).toBe(undefined);
  expect(await clicked).toEqual({ url: "http://localhost:55000/another" });
  expect(released).toEqual([1]);
  const late = ports.acquire("host", "http://localhost:3000/late");
  reply(2, event);
  ports.release();
  expect(await late).toBe(undefined);
  expect(released).toEqual([1, 2, 3]);
  const missing = ports.acquire("host", "http://localhost:3000/missing");
  reply(3, { mappings: [] });
  expect(await missing).toEqual({ error: "browserFailed" });
  expect(released).toEqual([1, 2, 3, 4]);
});
