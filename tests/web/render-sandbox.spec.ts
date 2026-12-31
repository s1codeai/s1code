import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import { expect, type Frame, type Locator, type Page, type Request } from "@playwright/test";
import { scenarioTest as test } from "./scenarios";
import { hostThatLeaves } from "./outage";

type Probe = { origin: string; hits: string[]; server: Server };

async function startProbe(): Promise<Probe> {
  const hits: string[] = [];
  const server = createServer((request, response) => {
    hits.push(`${request.method} ${request.url}`);
    response.end("probe");
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address() as AddressInfo;
  return { origin: `http://127.0.0.1:${port}`, hits, server };
}

function ownAsset(page: Page, request: Request): boolean {
  if (request.serviceWorker()) return false;
  const url = new URL(request.url());
  return request.frame() === page.mainFrame() && url.hostname === "127.0.0.1" && url.pathname.startsWith("/api/assets/");
}

function foreignRequests(page: Page): Request[] {
  const app = new URL(page.url() || "http://127.0.0.1").origin;
  const seen: Request[] = [];
  page.context().on("request", (request) => {
    const url = request.url();
    if (url.startsWith("data:") || url.startsWith("about:") || url.startsWith("blob:")) return;
    if (ownAsset(page, request)) return;
    if (new URL(url).origin !== app) seen.push(request);
  });
  return seen;
}

function reached(requests: Request[]): string[] {
  return requests
    .filter((request) => !/BLOCKED_BY_CSP|csp/i.test(request.failure()?.errorText ?? ""))
    .map((request) => `${request.url()} ${request.failure()?.errorText ?? "sent"}`);
}

async function frameWith(page: Page, selector: string, count: number): Promise<Frame[]> {
  let found: Frame[] = [];
  await expect.poll(async () => {
    found = [];
    for (const frame of page.frames()) {
      if (frame === page.mainFrame()) continue;
      if ((await frame.locator(selector).count().catch(() => 0)) > 0) found.push(frame);
    }
    return found.length >= count;
  }, { timeout: 20000 }).toBe(true);
  return found;
}

let probe: Probe;

test.beforeEach(async () => {
  probe = await startProbe();
});

test.afterEach(async () => {
  await new Promise((resolve) => probe.server.close(resolve));
});

test("a hostile html_render page reaches no network, no parent and sends nothing but its height", async ({ page, startChat }) => {
  await page.goto("/");
  const foreign = foreignRequests(page);
  const appUrl = page.url();
  const title = await page.title();
  await startChat("render", `Render page-only probe=${probe.origin}`);
  await expect(page.getByText("The parser report is above.", { exact: true }).filter({ visible: true })).toBeVisible({ timeout: 20000 });
  const [frame] = await frameWith(page, "h1", 1);
  await expect.poll(() => frame!.evaluate(() => document.documentElement.dataset.done ?? ""), { timeout: 10000 }).toBe("1");
  await expect.poll(() => frame!.evaluate(() => document.documentElement.dataset.blocked ?? "")).toContain("page-fetch");
  const blocked = await frame!.evaluate(() => document.documentElement.dataset.blocked ?? "");
  for (const name of ["page-style.css", "page-script.js", "page-image.png", "page-beacon.png", "page-fetch", "page-form"]) {
    expect(blocked).toContain(`${probe.origin}/${name}`);
  }
  const origin = await frame!.evaluate(() => window.origin);
  expect(origin).toBe("null");
  const parentReadable = await frame!.evaluate(() => {
    try {
      return window.parent.document.title.length >= 0;
    } catch {
      return false;
    }
  });
  expect(parentReadable).toBe(false);
  const box = await (await frame!.frameElement()).boundingBox();
  expect(box!.height).toBeGreaterThanOrEqual(80);
  expect(box!.height).toBeLessThan(2000);
  const heading = page.getByTestId("render-frame").frameLocator("iframe").locator("h1");
  await heading.hover();
  await expect(page.getByTestId("render-actions")).toHaveCSS("opacity", "1");
  await page.getByTestId("render-open-panel").click();
  const output = page.getByTestId("render-panel-frame").frameLocator("iframe");
  await expect(output.locator("h1")).toHaveText("Parser report");
  await expect(output.locator("html")).toHaveAttribute("data-done", "1");
  await expect(output.locator("html")).toHaveAttribute("data-blocked", /page-fetch/);
  await expect.poll(() => output.locator("html").evaluate(() => window.origin)).toBe("null");
  expect(page.url()).toBe(appUrl);
  await expect.poll(() => page.title()).toBe(title);
  expect(probe.hits).toEqual([]);
  expect(reached(foreign)).toEqual([]);
});

test("fenced mermaid renders in the sandbox while a hostile diagram reaches no network", async ({ page, startChat }) => {
  await page.goto("/");
  const foreign = foreignRequests(page);
  await startChat("render", `Render the samples probe=${probe.origin}`);
  await expect(page.getByText("Render samples", { exact: true }).filter({ visible: true })).toBeVisible({ timeout: 20000 });
  const diagrams = page.getByTestId("mermaid-diagram").filter({ visible: true }).locator("iframe");
  await expect(diagrams).toHaveCount(2, { timeout: 20000 });
  const labels: (string | null)[] = [];
  for (const frame of await diagrams.all()) {
    await expect(frame).toHaveCSS("opacity", "1", { timeout: 20000 });
    const drawing = frame.contentFrame().locator("#d svg");
    await expect(drawing).toBeVisible();
    await expect.poll(() => drawing.evaluate(() => window.origin)).toBe("null");
    const box = await frame.boundingBox();
    expect(box!.height).toBeGreaterThanOrEqual(80);
    expect(box!.height).toBeLessThanOrEqual(2000);
    labels.push(await drawing.textContent());
  }
  expect(labels.some((label) => label?.includes("Output"))).toBe(true);
  const toggle = page.getByTestId("mermaid-toggle").filter({ visible: true }).first();
  const code = page.getByTestId("mermaid-code").filter({ visible: true });
  await toggle.click();
  await expect(code).toHaveCount(1);
  await toggle.click();
  await expect(code).toHaveCount(0);
  expect(probe.hits).toEqual([]);
  expect(reached(foreign)).toEqual([]);
});

test("returning to a conversation restores its HTML without fetching the attachment again", async ({ page, startChat }) => {
  const reads: { thread_id: string; attachment_id: string }[] = [];
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const request = JSON.parse(String(data));
      if (request.op === "html_render.read") reads.push(request.params);
      server.send(data);
    });
  });
  await startChat("render", "Render page-only");
  const sidebar = page.getByTestId("sidebar");
  const selected = sidebar.locator('[data-testid^="thread-thr_"][aria-selected="true"]');
  const frame = page.getByTestId("render-frame");
  await expect(frame).toBeVisible();
  const rowId = (await selected.getAttribute("data-testid"))!;
  const row = page.getByTestId(rowId);
  const attachmentReads = () => reads.filter(({ thread_id }) => rowId === "thread-" + thread_id);
  await expect(frame.frameLocator("iframe").locator("h1")).toHaveText("Parser report");
  await expect(page.getByTestId("copy-answer")).toBeVisible();
  expect(attachmentReads()).toHaveLength(1);
  await page.getByTestId("nav-new").click();
  await expect(frame).toHaveCount(0);
  await row.click();
  await expect(frame.frameLocator("iframe").locator("h1")).toHaveText("Parser report");
  await expect(frame.locator("iframe")).toHaveCSS("opacity", "1");
  const heading = frame.frameLocator("iframe").locator("h1");
  await heading.hover();
  await expect(page.getByTestId("render-actions")).toHaveCSS("opacity", "1");
  await page.getByTestId("render-enlarge").click();
  const enlarged = page.getByTestId("render-enlarged");
  await expect(enlarged.frameLocator("iframe").locator("h1")).toHaveText("Parser report");
  await page.getByTestId("dialog-close").click();
  await expect(enlarged).toHaveCount(0);
  const offer = (text: string) => heading.evaluate((_, value) => {
    (window as Window & { s1SetQuote?: (text: string) => void }).s1SetQuote?.(value);
  }, text);
  await offer("Width: 156 px");
  const reference = page.getByTestId("draft-result");
  await expect(reference).toHaveCount(0);
  await heading.hover();
  await page.getByTestId("render-quote").click();
  await expect(reference).toHaveCount(1);
  await offer("Width: 244 px");
  await reference.click({ button: "right" });
  await page.getByTestId("result-snapshot").click();
  const preview = page.getByTestId("result-reference-preview");
  await expect(preview).toContainText("Width: 156 px");
  await expect(preview).not.toContainText("244 px");
  await page.getByTestId("result-remove").click();
  await expect(reference).toHaveCount(0);
  expect(attachmentReads()).toHaveLength(1);
});

test("finishing a page-only turn keeps the interactive frame and leaves no empty work summary", async ({ page, startChat }) => {
  const finished = Promise.withResolvers<() => void>();
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    const waiting: (string | Buffer)[] = [];
    let heldStream: string | undefined;
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      if (!heldStream && frame.event?.type === "turn_ended") {
        heldStream = frame.stream;
        finished.resolve(() => {
          heldStream = undefined;
          for (const message of waiting) route.send(message);
        });
      }
      if (heldStream && frame.stream === heldStream) waiting.push(data);
      else route.send(data);
    });
  });
  await startChat("render", "Keep the page-only result in place");
  const release = await finished.promise;
  const frame = page.getByTestId("render-frame");
  const heading = frame.frameLocator("iframe").locator("h1");
  await expect(page.getByTestId("working")).toBeVisible();
  await expect(heading).toHaveText("Parser report");
  await heading.evaluate(element => { element.dataset.selected = "Pairs"; });
  release();
  await expect(page.getByTestId("copy-answer")).toBeVisible();
  await expect(page.getByTestId("worked")).toHaveCount(0);
  await expect(frame).toHaveCount(1);
  await expect(heading).toHaveAttribute("data-selected", "Pairs");
});

test("a loaded HTML result stays in place and keeps its state across a reconnect", async ({ page, startChat }) => {
  let reads = 0;
  const host = await hostThatLeaves(page, ({ op }) => {
    if (op === "html_render.read") reads++;
  });
  await startChat("render", "Keep this page-only report");
  const frame = page.getByTestId("render-frame");
  const heading = frame.frameLocator("iframe").locator("h1");
  const answer = page.getByText("The parser report is above.", { exact: true }).filter({ visible: true });
  await expect(heading).toHaveText("Parser report");
  await expect(answer).toBeVisible();
  await expect(page.getByTestId("copy-answer")).toBeVisible();
  await heading.evaluate(element => { element.dataset.selected = "Pairs"; });
  await expect.poll(async () => (await frame.boundingBox())?.y).toBeLessThan((await answer.boundingBox())!.y);
  await heading.hover();
  await page.getByTestId("render-open-panel").click();
  const panel = page.getByTestId("render-panel-frame").frameLocator("iframe").locator("h1");
  await expect(panel).toHaveText("Parser report");
  await panel.evaluate(element => { element.dataset.selected = "Keys"; });
  await host.leave();
  try {
    await expect(page.getByTestId("thread-env")).toHaveAccessibleDescription(/Reconnecting/);
    await expect(heading).toHaveAttribute("data-selected", "Pairs");
    await expect(panel).toHaveAttribute("data-selected", "Keys");
  } finally {
    host.comeBack();
  }
  await expect(page.getByTestId("thread-env")).toHaveAccessibleDescription("", { timeout: 20000 });
  await expect(heading).toHaveAttribute("data-selected", "Pairs");
  await expect(panel).toHaveAttribute("data-selected", "Keys");
  expect(reads).toBe(1);
});

test("a pending HTML result opens in the workbench and shares its first read", async ({ page, startChat }) => {
  const held = Promise.withResolvers<() => void>();
  let reads = 0;
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      if (JSON.parse(String(data)).op === "html_render.read" && ++reads === 1) held.resolve(() => server.send(data));
      else server.send(data);
    });
  });
  await startChat("render", "Open the page-only report before it arrives");
  const read = await held.promise;
  await page.getByTestId("render-loading").hover();
  const open = page.getByTestId("render-open-panel");
  await expect(open).toBeVisible();
  await open.click();
  await expect(page.getByTestId("render-panel")).toBeVisible();
  read();
  for (const id of ["render-frame", "render-panel-frame"]) {
    await expect(page.getByTestId(id).frameLocator("iframe").locator("h1")).toHaveText("Parser report");
  }
  expect(reads).toBe(1);
});

const pages = [
  { name: "short", tallest: 200, end: false },
  { name: "long", tallest: 3000, end: true },
  { name: "fixed", tallest: 260, end: true },
  { name: "panes", tallest: 260, end: true },
  { name: "viewport", tallest: 400, end: true },
  { name: "overlay", tallest: 260, end: true },
];

for (const { name, tallest, end } of pages) {
  test(`the ${name} page fills the panel and the enlarged view and scrolls to its end there`, async ({ page, startChat }) => {
    await startChat("render", `Render page-only page=docs/pages/${name}.html`);
    const chat = page.getByTestId("render-frame");
    const title = chat.frameLocator("iframe").locator("h1, header").first();
    await expect(title).toBeVisible();
    await expect(page.getByTestId("copy-answer")).toBeVisible();
    const tall = async () => (await chat.boundingBox())!.height;
    await expect.poll(tall).toBeLessThanOrEqual(tallest);
    await expect.poll(tall).toBeGreaterThanOrEqual(name === "short" ? 80 : 230);
    const transcript = page.getByTestId("conversation");
    await transcript.hover();
    await page.mouse.wheel(0, -20000);
    await expect(title).toBeInViewport();
    const place = (await title.boundingBox())!.y;

    const readsToTheEnd = async (frame: Locator, area: Locator, byKey: boolean) => {
      const content = frame.frameLocator("iframe");
      await expect(frame.locator("iframe")).toHaveCSS("opacity", "1");
      const [inner, outer] = [(await frame.boundingBox())!, (await area.boundingBox())!];
      expect(inner.height).toBeGreaterThan(outer.height - 70);
      if (!end) return;
      const last = content.locator("#end");
      if (byKey) {
        await content.locator("h1, header").first().click();
        if (name === "panes" || name === "overlay") await content.locator("main").focus();
        await page.keyboard.press("End");
      } else {
        await page.mouse.move(inner.x + inner.width / 2, inner.y + inner.height / 2);
        await page.mouse.wheel(0, 20000);
      }
      await expect(last).toBeInViewport();
    };

    await title.hover();
    await page.getByTestId("render-enlarge").click();
    const viewer = page.getByTestId("render-preview");
    await readsToTheEnd(page.getByTestId("render-enlarged"), viewer, false);
    await page.getByTestId("dialog-close").click();
    await expect(viewer).toHaveCount(0);
    await expect.poll(async () => Math.abs((await title.boundingBox())!.y - place)).toBeLessThan(1);

    await title.hover();
    await page.getByTestId("render-open-panel").click();
    const panel = page.getByTestId("render-panel");
    await readsToTheEnd(page.getByTestId("render-panel-frame"), panel, false);
    await page.getByTestId("render-panel-frame").hover();
    await page.mouse.wheel(0, -20000);
    await readsToTheEnd(page.getByTestId("render-panel-frame"), panel, true);
  });
}
